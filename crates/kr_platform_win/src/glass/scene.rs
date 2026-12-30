//! The interface thread's side of the glass: which surfaces lie over which
//! browser window, and the part of its page that they need.
//!
//! Surfaces change without an [`App`] at hand, so a change only wakes the
//! interface thread, and [`reconcile`] then does the rest once for all of them.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
};

use gpui::{App, Global};
use windows::{
    UI::Composition::ContainerVisual,
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{GA_ROOTOWNER, GetAncestor},
    },
};

use super::{
    gpu::round_up,
    material::{GlassGeometry, GlassLook},
    visual::GlassVisual,
    window_moves::MoveWatch,
    worker::{self, Command, Event, FrameId, SurfaceId},
};
use crate::system_theme::notify_glass_changed;

/// The page's area is asked for in steps of this many DIPs: the browser makes
/// a new texture for each new area, and a surface may change with each frame.
const AREA_STEP: f32 = 64.0;
/// A smaller area is asked for once it is less than this part of the last one.
const SHRINK_BELOW: f32 = 0.25;
/// Glass is given up for the session after this many device failures.
const FAILURE_LIMIT: u32 = 4;

static GIVEN_UP: AtomicBool = AtomicBool::new(false);

/// Whether this computer can draw glass, as far as is known.
pub(crate) fn supported() -> bool {
    !GIVEN_UP.load(Ordering::Acquire)
}

/// The part of a browser window's page that its glass needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRequest {
    pub revision: u64,
    /// `x`, `y`, `width` and `height` in DIPs of the window's client area, or
    /// `None` once no glass is left.
    pub area: Option<[f32; 4]>,
    pub scale: f32,
    /// How far around the area pixels are read, in DIPs.
    pub sampling_margin: f32,
    /// The graphics adapter that has to hold the copy.
    pub adapter: u64,
}

/// Asks the browser for its page.
pub type RequestPage = Rc<dyn Fn(PageRequest, &mut App)>;

struct Frame {
    request: RequestPage,
    revision: u64,
    asked: Option<PageRequest>,
}

struct Entry {
    id: SurfaceId,
    window: HWND,
    frame: FrameId,
    place: Cell<Option<(GlassPlace, GlassLook)>>,
    /// What the worker knows.
    shown: Cell<Option<(GlassGeometry, GlassLook)>>,
    visual: RefCell<GlassVisual>,
    removed: Cell<bool>,
}

impl Entry {
    /// Tells the worker where the glass is now. Returns whether that is news.
    fn show(&self) -> bool {
        let Some((place, look)) = self.place.get().filter(|_| !self.removed.get()) else {
            return false;
        };
        let Some((x, y)) = client_offset(self.window, self.frame.window()) else {
            return false;
        };
        let geometry = GlassGeometry {
            x: (place.x + x) as f32,
            y: (place.y + y) as f32,
            width: place.width,
            height: place.height,
            corner_radius: place.corner_radius,
            scale: place.scale,
        };
        if self.shown.replace(Some((geometry, look))) == Some((geometry, look)) {
            return false;
        }
        worker::send(Command::Show {
            surface: self.id,
            frame: self.frame,
            geometry,
            look,
        });
        true
    }
}

#[derive(Default)]
struct GlassScene {
    events: Option<Receiver<Event>>,
    adapter: Option<u64>,
    frames: HashMap<FrameId, Frame>,
    surfaces: HashMap<SurfaceId, Rc<Entry>>,
    last_id: u64,
    failures: u32,
    closed: bool,
}

impl Global for GlassScene {}

/// Lets surfaces over the browser window `frame` be made of glass.
pub fn register_browser_window(frame: HWND, request: RequestPage, cx: &mut App) {
    if !cx.has_global::<GlassScene>() {
        cx.set_global(GlassScene::default());
        cx.on_app_quit(|cx| {
            let scene = std::mem::replace(
                cx.global_mut::<GlassScene>(),
                GlassScene {
                    closed: true,
                    ..GlassScene::default()
                },
            );
            for entry in scene.surfaces.values() {
                entry.removed.set(true);
                entry.visual.borrow_mut().unmount();
            }
            // Joined here, outside the loader lock.
            worker::stop();
            std::future::ready(())
        })
        .detach();
    }
    cx.global_mut::<GlassScene>().frames.insert(
        FrameId::of(frame),
        Frame {
            request,
            revision: 0,
            asked: None,
        },
    );
}

/// Forgets a browser window that is about to close.
pub fn unregister_browser_window(frame: HWND, cx: &mut App) {
    if cx.has_global::<GlassScene>() {
        let frame = FrameId::of(frame);
        let scene = cx.global_mut::<GlassScene>();
        scene.frames.remove(&frame);
        scene.surfaces.retain(|_, entry| {
            if entry.frame == frame {
                entry.take_down();
            }
            entry.frame != frame
        });
    }
}

impl Entry {
    fn take_down(&self) {
        if !self.removed.replace(true) {
            self.visual.borrow_mut().unmount();
            worker::send(Command::Hide(self.id));
        }
    }
}

/// One piece of glass. Dropping it takes it down.
pub(crate) struct GlassSurface {
    entry: Rc<Entry>,
    _moves: MoveWatch,
}

/// Where a piece of glass lies in its own window, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlassPlace {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) corner_radius: f32,
    pub(crate) scale: f32,
}

impl GlassSurface {
    /// Makes glass for `window` if it belongs to a browser window with a page.
    pub(crate) fn new(window: HWND, cx: &mut App) -> Option<Self> {
        // SAFETY: `window` is a live window of this thread.
        let frame = FrameId::of(unsafe { GetAncestor(window, GA_ROOTOWNER) });
        let scene = cx.try_global::<GlassScene>()?;
        if scene.closed || !supported() || !scene.frames.contains_key(&frame) {
            return None;
        }
        let events = worker::start(notify_glass_changed);
        let scene = cx.global_mut::<GlassScene>();
        if events.is_some() {
            scene.events = events;
        }
        scene.last_id += 1;
        let entry = Rc::new(Entry {
            id: SurfaceId(scene.last_id),
            window,
            frame,
            place: Cell::new(None),
            shown: Cell::new(None),
            visual: RefCell::default(),
            removed: Cell::new(false),
        });
        scene.surfaces.insert(entry.id, Rc::clone(&entry));
        let moves = MoveWatch::new(window, entry.id);
        Some(Self {
            entry,
            _moves: moves,
        })
    }

    /// Puts the glass at `place`, inside `parent`, whose corner is at `origin`
    /// in the window.
    pub(crate) fn update(
        &self,
        parent: &ContainerVisual,
        origin: (f32, f32),
        place: GlassPlace,
        look: GlassLook,
    ) {
        if self.entry.removed.get() {
            return;
        }
        let size = (round_up(place.width), round_up(place.height));
        let offset = (place.x as f32 - origin.0, place.y as f32 - origin.1);
        if let Err(error) = self.entry.visual.borrow_mut().mount(parent, offset, size) {
            log::warn!("glass: the compositor refused a surface: {error}");
            return;
        }
        self.entry.place.set(Some((place, look)));
        if self.entry.show() {
            notify_glass_changed();
        }
    }
}

impl Drop for GlassSurface {
    fn drop(&mut self) {
        self.entry.take_down();
        notify_glass_changed();
    }
}

/// How far `window`'s client area lies from `frame`'s, in pixels.
fn client_offset(window: HWND, frame: HWND) -> Option<(i32, i32)> {
    let origin = |window: HWND| {
        let mut point = POINT::default();
        // SAFETY: `point` is writable, and a dead window only fails the call.
        unsafe { ClientToScreen(window, &raw mut point) }
            .as_bool()
            .then_some(point)
    };
    let (inner, outer) = (origin(window)?, origin(frame)?);
    Some((inner.x - outer.x, inner.y - outer.y))
}

/// Takes up what the worker finished and what surfaces changed, then asks each
/// browser window for the part of its page that its glass needs now.
pub(crate) fn reconcile(cx: &mut App) {
    if !cx.has_global::<GlassScene>() {
        return;
    }
    let scene = cx.global_mut::<GlassScene>();
    scene.surfaces.retain(|_, entry| !entry.removed.get());
    let lost = scene.take_events();
    if lost && scene.failures >= FAILURE_LIMIT {
        log::warn!("glass: given up for this session");
        GIVEN_UP.store(true, Ordering::Release);
        for entry in std::mem::take(&mut scene.surfaces).into_values() {
            entry.take_down();
        }
    }
    let given_up = lost && !supported();
    for entry in scene.surfaces.values() {
        entry.show();
    }
    // The browser may answer at once, so nothing is borrowed while it's asked.
    let mut asks = Vec::new();
    let frames: Vec<FrameId> = scene.frames.keys().copied().collect();
    for id in frames {
        if lost {
            asks.extend(scene.ask(id, true));
        }
        asks.extend(scene.ask(id, false));
    }
    for (request, ask) in asks {
        ask(request, cx);
    }
    if given_up {
        crate::system_theme::refresh_system_colors(cx);
    }
}

impl GlassScene {
    /// Returns whether the worker lost its device.
    fn take_events(&mut self) -> bool {
        let mut lost = false;
        let Some(events) = &self.events else {
            return lost;
        };
        for event in events.try_iter() {
            let (id, result) = match event {
                Event::Adapter(adapter) => {
                    self.adapter = Some(adapter);
                    continue;
                }
                Event::Lost => {
                    lost = true;
                    self.failures += 1;
                    self.adapter = None;
                    for entry in self.surfaces.values() {
                        entry.visual.borrow_mut().lose();
                        entry.shown.set(None);
                    }
                    continue;
                }
                Event::Surface(id, chain) => (
                    id,
                    self.surfaces
                        .get(&id)
                        .map(|entry| entry.visual.borrow_mut().set_chain(chain.0)),
                ),
                Event::Drawn(id) => (
                    id,
                    self.surfaces
                        .get(&id)
                        .map(|entry| entry.visual.borrow_mut().set_drawn()),
                ),
            };
            if let Some(Err(error)) = result {
                log::warn!("glass: the compositor refused surface {}: {error}", id.0);
            }
        }
        lost
    }

    /// The next request for a browser window, if it differs from the last.
    /// `stop` gives the textures back so that new ones come.
    fn ask(&mut self, id: FrameId, stop: bool) -> Option<(PageRequest, RequestPage)> {
        let last = self.frames.get(&id)?.asked;
        let needed = if stop { None } else { self.needed(id) };
        let request = match needed {
            Some((edges, scale, sampling_margin)) => {
                // The worker names its adapter once its device is ready.
                let adapter = self.adapter?;
                let last = last.filter(|last| {
                    (last.scale - scale).abs() < f32::EPSILON && last.adapter == adapter
                });
                PageRequest {
                    revision: 0,
                    area: Some(page_area(edges, last.and_then(|last| last.area))),
                    scale,
                    sampling_margin: last.map_or(sampling_margin, |last| {
                        last.sampling_margin.max(sampling_margin)
                    }),
                    adapter,
                }
            }
            None => PageRequest {
                revision: 0,
                area: None,
                ..last?
            },
        };
        let frame = self.frames.get_mut(&id)?;
        if frame.asked == Some(request) || frame.asked.is_none() && request.area.is_none() {
            return None;
        }
        frame.asked = Some(request);
        frame.revision += 1;
        Some((
            PageRequest {
                revision: frame.revision,
                ..request
            },
            Rc::clone(&frame.request),
        ))
    }

    /// The edges of all glass over a browser window in DIPs, its scale and the
    /// widest margin.
    fn needed(&self, id: FrameId) -> Option<([f32; 4], f32, f32)> {
        self.surfaces
            .values()
            .filter(|entry| entry.frame == id)
            .filter_map(|entry| entry.shown.get())
            .map(|(geometry, look)| {
                let scale = geometry.scale;
                let edges = [
                    geometry.x / scale,
                    geometry.y / scale,
                    (geometry.x + geometry.width as f32) / scale,
                    (geometry.y + geometry.height as f32) / scale,
                ];
                (edges, scale, look.preset.sampling_margin())
            })
            .reduce(|(all, scale, widest), (edges, _, margin)| {
                (joined(all, edges), scale, widest.max(margin))
            })
    }
}

fn joined(first: [f32; 4], second: [f32; 4]) -> [f32; 4] {
    let [left, top, right, bottom] = first;
    let [other_left, other_top, other_right, other_bottom] = second;
    [
        left.min(other_left),
        top.min(other_top),
        right.max(other_right),
        bottom.max(other_bottom),
    ]
}

/// The area to ask for around `edges`: the last one while it still fits.
fn page_area(edges: [f32; 4], last: Option<[f32; 4]>) -> [f32; 4] {
    let [left, top, right, bottom] = edges;
    let down = |value: f32| (value / AREA_STEP).floor() * AREA_STEP;
    let up = |value: f32| (value / AREA_STEP).ceil() * AREA_STEP;
    let (x, y) = (down(left), down(top));
    let area = [x, y, up(right) - x, up(bottom) - y];
    let [_, _, width, height] = area;
    last.filter(|[x, y, last_width, last_height]| {
        *x <= left
            && *y <= top
            && x + last_width >= right
            && y + last_height >= bottom
            && width * height >= last_width * last_height * SHRINK_BELOW
    })
    .unwrap_or(area)
}

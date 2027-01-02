//! Steady and compact reveal child GPUI surfaces mounted on the host frame.

use std::{
    cell::{Cell, RefCell},
    io,
    rc::{Rc, Weak},
};

use gpui::{
    AnyWindowHandle, App, ApplicationHandle, AsyncApp, Bounds, Entity, Subscription, Window,
    WindowHandle, point, px, size,
};
use kr_core::{core::geometry::Rect, model::layout::ToolbarLayout};
use kr_shell::{ChatPart, ChromeRoot, ChromeRootEvent, ChromeSurface, ShellSession, mount_chrome};
use log::Level;

use crate::{
    input::{InputState, SurfaceKind},
    logging,
    platform::{
        self, NativeWindow, hosted_window::hosted_options, input::SurfaceRegistration,
        native_handle,
    },
    reentrancy,
    snapshot::ShellSnapshot,
    stats::ShellRenderStats,
    url_drop_target,
};

/// How long a window that the layout has no use for is kept, in case the
/// layout changes back.
#[cfg(windows)]
const UNUSED_KEPT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SurfaceVisibility {
    Hide,
    HoldForRetract,
    Show,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PlacedSurface {
    visible: bool,
    rect: Option<(i32, i32, i32, i32)>,
}

/// Snapshot of layout rectangles and visibility flags needed to place child
/// HWNDs without holding a `Ref<ShellSnapshot>` borrow across Win32 calls.
#[derive(Clone, Copy)]
pub(super) struct SurfacePlacement {
    presented: bool,
    scale_factor: f32,
    sidebar_visible: bool,
    sidebar_overlays: bool,
    sidebar: Rect,
    sidebar_island: Rect,
    /// The window with the sidebar that is sliding out.
    sidebar_leaving: Option<ChromeSurface>,
    toolbar_visible: bool,
    toolbar_overlays: bool,
    toolbar: Rect,
    toolbar_island: Rect,
    /// Only Sidebar's revealed top strip borrows `toolbar_reveal`
    /// (`shell_view.cpp:623-631, 710-715`).
    caption_bar: bool,
    caption_bar_overlay: bool,
    caption_strip: Rect,
    library_shown: bool,
    library: Rect,
    #[cfg(target_os = "linux")]
    library_panel: Rect,
    /// First-run setup covers the whole client while it is open.
    onboarding: bool,
    /// Empty while the active tab isn't a new one.
    start_page: Rect,
    /// Empty while the window shows no chat.
    chat_top: Rect,
    chat_bottom: Rect,
    chat_edge: Rect,
    #[cfg(windows)]
    fullscreen: bool,
    client: Rect,
}

impl SurfacePlacement {
    pub(super) fn from_snapshot(snapshot: &ShellSnapshot) -> Self {
        let layout = &snapshot.layout;
        let single_caption_overlay = layout.toolbar_layout == ToolbarLayout::Single
            && layout.caption_overlay
            && !snapshot.fullscreen()
            && !layout.quick;
        let caption_bar = layout.toolbar_layout == ToolbarLayout::Single
            && !layout.caption_strip.is_empty()
            && !snapshot.fullscreen()
            && !layout.quick;
        Self {
            presented: snapshot.presented,
            scale_factor: snapshot.window.scale_factor,
            sidebar_visible: layout.sidebar_visible,
            sidebar_overlays: layout.sidebar_overlays,
            sidebar: layout.sidebar,
            sidebar_island: layout.sidebar_island,
            sidebar_leaving: snapshot.sidebar_leaving,
            toolbar_visible: layout.toolbar_visible,
            toolbar_overlays: layout.toolbar_overlays,
            toolbar: layout.toolbar,
            toolbar_island: layout.toolbar_island,
            caption_bar,
            caption_bar_overlay: single_caption_overlay,
            caption_strip: layout.caption_strip,
            library_shown: snapshot.library_shown,
            library: snapshot.library,
            #[cfg(target_os = "linux")]
            library_panel: snapshot.library_panel,
            onboarding: snapshot.onboarding.is_some(),
            start_page: snapshot.start_page,
            chat_top: snapshot.chat_top,
            chat_bottom: snapshot.chat_bottom,
            chat_edge: snapshot.chat_edge,
            #[cfg(windows)]
            fullscreen: snapshot.fullscreen(),
            client: snapshot.window.client,
        }
    }

    /// Whether this window's sidebar is sliding out and hides after that.
    fn leaves(&self, window: ChromeSurface) -> bool {
        self.presented && self.sidebar_leaving == Some(window)
    }

    /// Whether this layout has no use for a window: the docked sidebar's in a
    /// layout that floats it, and the other way round. Leaving full screen
    /// brings the docked ones back at once, so none counts there.
    #[cfg(windows)]
    fn unused(&self, window: ChromeSurface) -> bool {
        if !self.presented || self.fullscreen || self.leaves(window) {
            return false;
        }
        match window {
            ChromeSurface::Sidebar => self.sidebar_overlays,
            ChromeSurface::SidebarReveal => !self.sidebar_overlays,
            ChromeSurface::Toolbar => self.toolbar_overlays,
            ChromeSurface::ToolbarReveal => {
                !self.toolbar_overlays && !self.caption_bar && !self.caption_bar_overlay
            }
            // The panel reports its own idling, and setup closes at its end.
            ChromeSurface::Library | ChromeSurface::Onboarding => false,
            ChromeSurface::StartPage => self.start_page.is_empty(),
            ChromeSurface::Chat(part) => self.chat(part).is_empty(),
        }
    }

    const fn chat(&self, part: ChatPart) -> Rect {
        match part {
            ChatPart::Top => self.chat_top,
            ChatPart::Bottom => self.chat_bottom,
            ChatPart::Edge => self.chat_edge,
        }
    }

    /// A surface that shows whenever it has a place.
    fn wherever_placed(&self, region: Rect) -> SurfaceVisibility {
        if self.presented && !region.is_empty() {
            SurfaceVisibility::Show
        } else {
            SurfaceVisibility::Hide
        }
    }

    /// Leaves a window where it is. Its own region is already gone.
    const fn stay(&self) -> (Rect, SurfaceVisibility) {
        (self.client, SurfaceVisibility::HoldForRetract)
    }
}

struct MountContext<'a> {
    frame: NativeWindow,
    shell_id: crate::registry::ShellId,
    owner: &'a Rc<SteadySurfaces>,
    session: &'a Entity<ShellSession>,
    input: &'a Rc<InputState>,
    snapshot: &'a Rc<RefCell<ShellSnapshot>>,
    alive: &'a Rc<Cell<bool>>,
    stats: &'a Rc<ShellRenderStats>,
}

struct SurfaceWindow {
    kind: ChromeSurface,
    raised: bool,
    hwnd: Rc<Cell<Option<NativeWindow>>>,
    opening: Rc<Cell<bool>>,
    window: Rc<Cell<Option<WindowHandle<ChromeRoot>>>>,
    registration: Rc<RefCell<Option<SurfaceRegistration>>>,
    subscription: Rc<RefCell<Option<Subscription>>>,
    placed: Rc<Cell<PlacedSurface>>,
    desired_visible: Rc<Cell<bool>>,
    show_serial: Rc<Cell<u64>>,
    show_task: RefCell<Option<gpui::Task<()>>>,
    /// Closes the window while the layout has no use for it.
    #[cfg(windows)]
    idle: RefCell<Option<gpui::Task<()>>>,
}

impl SurfaceWindow {
    fn new(kind: ChromeSurface, raised: bool) -> Self {
        Self {
            kind,
            raised,
            hwnd: Rc::new(Cell::new(None)),
            opening: Rc::new(Cell::new(false)),
            window: Rc::new(Cell::new(None)),
            registration: Rc::new(RefCell::new(None)),
            subscription: Rc::new(RefCell::new(None)),
            placed: Rc::new(Cell::new(PlacedSurface {
                visible: false,
                rect: None,
            })),
            desired_visible: Rc::new(Cell::new(false)),
            show_serial: Rc::new(Cell::new(0)),
            show_task: RefCell::new(None),
            #[cfg(windows)]
            idle: RefCell::new(None),
        }
    }

    /// Opens the hidden window at `region`, so its first drawing already has the
    /// final layout. With `at_once` it has drawn when this returns; otherwise
    /// it opens on a later turn of the UI thread.
    fn open(
        &self,
        mount: &MountContext<'_>,
        region: Rect,
        at_once: bool,
        cx: &mut App,
    ) -> io::Result<()> {
        let mut options = hosted_options(
            mount.frame,
            Bounds::new(
                point(px(region.x), px(region.y)),
                size(px(region.width.max(1.0)), px(region.height.max(1.0))),
            ),
        )?;
        options.show = false;

        let kind = self.kind;
        let surface_session = mount.session.clone();
        let hwnd_slot = Rc::clone(&self.hwnd);
        let reg_slot = Rc::clone(&self.registration);
        let mount_frame = mount.frame;
        let mount_shell_id = mount.shell_id;
        let input_state = Rc::clone(mount.input);
        let frame_stats = Rc::clone(mount.stats);
        let frame_placed = Rc::clone(&self.placed);

        let build = move |window: &mut Window, cx: &mut App| {
            if let Some(hwnd) = native_handle(window) {
                hwnd_slot.set(Some(hwnd));
                match SurfaceRegistration::new(hwnd, &input_state, SurfaceKind::Chrome) {
                    Ok(registration) => {
                        *reg_slot.borrow_mut() = Some(registration);
                    }
                    Err(error) => {
                        logging::write(
                            Level::Error,
                            &format!("embed: native surface registration failed: {error}"),
                        );
                    }
                }
            }
            url_drop_target::attach(window, mount_frame, mount_shell_id);
            if crate::stats::ui_stats_enabled() {
                window.set_frame_timing_callback(Some(Box::new(move |timing| {
                    frame_stats.record_frame(kind, timing, frame_placed.get().visible);
                })));
            }
            let root = mount_chrome(&surface_session, kind, window, cx);
            root.update(cx, |root, _| root.set_owns_window());
            root
        };

        let mounted = self.mounted(mount);
        if at_once {
            match cx.open_window_now(options, build) {
                Ok(window) => mounted(window, cx),
                Err(error) => log_open_failure(kind, &error),
            }
            return Ok(());
        }

        let open = cx.open_window(options, build);
        let surfaces = Rc::clone(mount.owner);
        let snap = Rc::clone(mount.snapshot);
        let shell_alive = Rc::clone(mount.alive);
        let opening = Rc::clone(&self.opening);
        self.opening.set(true);
        cx.spawn(async move |cx: &mut AsyncApp| {
            let result = open.await;
            opening.set(false);
            match result {
                Ok(window) => {
                    if !shell_alive.get() {
                        let _closed = window.update(cx, |_, window, _| window.remove_window());
                        return;
                    }
                    cx.update(|cx| {
                        mounted(window, cx);
                        let placement = SurfacePlacement::from_snapshot(&snap.borrow());
                        surfaces.place(placement, Some(cx));
                    });
                }
                Err(error) => log_open_failure(kind, &error),
            }
        })
        .detach();
        Ok(())
    }

    /// What follows once this surface's window has opened.
    fn mounted(
        &self,
        mount: &MountContext<'_>,
    ) -> impl FnOnce(WindowHandle<ChromeRoot>, &mut App) + 'static {
        let kind = self.kind;
        let raised = self.raised;
        let shell_id = mount.shell_id;
        let window_slot = Rc::clone(&self.window);
        let sub_slot = Rc::clone(&self.subscription);
        let hwnd_slot = Rc::clone(&self.hwnd);
        let placed_slot = Rc::clone(&self.placed);
        let desired_slot = Rc::clone(&self.desired_visible);
        let serial_slot = Rc::clone(&self.show_serial);
        let snap = Rc::clone(mount.snapshot);
        let input_for_hide = Rc::clone(mount.input);
        let owner = Rc::downgrade(mount.owner);
        move |window, cx| {
            if raised {
                match window.entity(cx) {
                    Ok(root) => {
                        let sub = cx.subscribe(&root, move |_, event: &ChromeRootEvent, cx| {
                            let visible = match *event {
                                ChromeRootEvent::RevealSettled { visible } => visible,
                                ChromeRootEvent::LibraryIdle => {
                                    let owner = Weak::clone(&owner);
                                    cx.defer(move |cx| {
                                        if let Some(surfaces) = owner.upgrade() {
                                            surfaces.close_unused_library(cx);
                                        }
                                    });
                                    return;
                                }
                            };
                            if visible {
                                // The caption buttons wait for the strip's
                                // slide (`shell_view.cpp:4048-4061`).
                                if kind == ChromeSurface::ToolbarReveal {
                                    crate::shell::chrome::on_toolbar_reveal_settled(shell_id);
                                }
                                return;
                            }
                            if surface_revealed(&snap.borrow(), kind) {
                                return;
                            }
                            hide_surface(&hwnd_slot, &placed_slot, &desired_slot, &serial_slot);
                            input_for_hide.set_reveal_retracting(kind, false);
                            input_for_hide.queue_focus_return();
                        });
                        *sub_slot.borrow_mut() = Some(sub);
                    }
                    Err(error) => logging::write(
                        Level::Error,
                        &format!("embed: reading {kind:?} root failed: {error:#}"),
                    ),
                }
            }
            window_slot.set(Some(window));
            if kind == ChromeSurface::Sidebar {
                let _warmed = window.update(cx, |_, window, _| {
                    window.on_next_frame(|_, cx| {
                        platform::popup_backdrop::warm_up(
                            kr_core::model::appearance::MenuMaterialKind::Default,
                            cx,
                        );
                    });
                });
            }
        }
    }

    fn place(
        &self,
        region: Rect,
        visibility: SurfaceVisibility,
        scale: f32,
        owner: &Weak<SteadySurfaces>,
        cx: Option<&mut App>,
    ) {
        if visibility == SurfaceVisibility::Hide || region.is_empty() {
            *self.show_task.borrow_mut() = None;
            hide_surface(
                &self.hwnd,
                &self.placed,
                &self.desired_visible,
                &self.show_serial,
            );
            return;
        }
        if visibility == SurfaceVisibility::HoldForRetract {
            return;
        }
        let Some(hwnd) = self.hwnd.get() else {
            return;
        };
        let prev = self.placed.get();

        #[expect(
            clippy::cast_possible_truncation,
            reason = "window client DIPs scaled for desktop DPI fit i32 pixels"
        )]
        let px_coord = |value: f32| (value * scale).round() as i32;
        let left = px_coord(region.x);
        let top = px_coord(region.y);
        // Round the client-space bottom/right edges cleanly, matching `PlaceIsland` (`shell_view.cpp:4014-4021`).
        let width = (px_coord(region.x + region.width) - left).max(1);
        let height = (px_coord(region.y + region.height) - top).max(1);
        let rect = (left, top, width, height);

        let moved_or_resized = prev.rect != Some(rect);
        let needs_show = !prev.visible;
        if !moved_or_resized && !needs_show {
            return;
        }

        // Resize and reposition hidden before `ShowWindow(SW_SHOWNA)` so
        // `WM_SIZE` resizes the renderer before visibility, and `ShowWindow`
        // runs outside any `App` lease so `WM_SHOWWINDOW` triggers `draw_window`
        // cleanly instead of `SWP_SHOWWINDOW` skipping `WM_SHOWWINDOW` (`events.rs:1533`).
        // `SteadySurfaces::restack` owns the sibling order.
        if moved_or_resized {
            #[cfg(target_os = "linux")]
            let placed =
                platform::place_surface_dips(hwnd, region.x, region.y, region.width, region.height);
            #[cfg(not(target_os = "linux"))]
            let placed = platform::place_surface(hwnd, left, top, width, height);
            if let Err(error) = placed {
                logging::write(
                    Level::Error,
                    &format!("embed: placing {:?} surface failed: {error}", self.kind),
                );
                return;
            }
        }

        if needs_show {
            self.placed.set(PlacedSurface {
                visible: false,
                rect: Some(rect),
            });
            self.desired_visible.set(true);
            let serial = self.show_serial.get().wrapping_add(1);
            self.show_serial.set(serial);
            if let Some(cx) = cx {
                let desired = Rc::clone(&self.desired_visible);
                let current_serial = Rc::clone(&self.show_serial);
                let placed = Rc::clone(&self.placed);
                let window_handle = self.window.get();
                let weak_owner = Weak::clone(owner);
                let task = cx.spawn(async move |cx: &mut AsyncApp| {
                    if !desired.get() || current_serial.get() != serial {
                        return;
                    }
                    if let Some(win) = window_handle {
                        let _refreshed = win.update(cx, |_, window, cx| {
                            cx.notify();
                            window.refresh();
                        });
                    }
                    if !desired.get() || current_serial.get() != serial {
                        return;
                    }
                    // Runs outside any `App` lease on the owning UI thread;
                    // `ShowWindow(SW_SHOWNA)` fires `WM_SHOWWINDOW` -> `draw_window`.
                    platform::show_surface(hwnd);
                    let now = placed.get();
                    placed.set(PlacedSurface {
                        visible: true,
                        rect: now.rect,
                    });
                    if let Some(surfaces) = weak_owner.upgrade() {
                        surfaces.restack();
                        // The host may have asked for a control in here.
                        crate::native_focus::finish(surfaces.shell_id, cx);
                    }
                });
                *self.show_task.borrow_mut() = Some(task);
            } else {
                platform::show_surface(hwnd);
                self.placed.set(PlacedSurface {
                    visible: true,
                    rect: Some(rect),
                });
            }
        } else {
            self.placed.set(PlacedSurface {
                visible: true,
                rect: Some(rect),
            });
        }
    }

    fn close(&self, cx: &mut App) {
        *self.show_task.borrow_mut() = None;
        self.desired_visible.set(false);
        self.show_serial.set(self.show_serial.get().wrapping_add(1));
        *self.subscription.borrow_mut() = None;
        if let Some(window) = self.window.take()
            && let Err(error) = window.update(cx, |_, window, _| window.remove_window())
        {
            logging::write(
                Level::Error,
                &format!("embed: closing {:?} window failed: {error:#}", self.kind),
            );
        }
        *self.registration.borrow_mut() = None;
        self.hwnd.set(None);
        // A window opened later starts at its own size.
        self.placed.set(PlacedSurface {
            visible: false,
            rect: None,
        });
    }
}

/// One surface with the region and visibility a layout gives it.
type SurfaceTarget<'a> = (&'a SurfaceWindow, Rect, SurfaceVisibility);

pub(super) struct SteadySurfaces {
    /// Whether the browser window has been on screen. Until it is about to be,
    /// no surface opens: see [`Self::open_with_frame`].
    frame_shown: Cell<bool>,
    /// Set while [`Self::open_with_frame`] opens them, which places them after.
    opening_with_frame: Cell<bool>,
    frame: NativeWindow,
    input: Rc<InputState>,
    shell_id: crate::registry::ShellId,
    session: gpui::WeakEntity<ShellSession>,
    snapshot: Rc<RefCell<ShellSnapshot>>,
    alive: Rc<Cell<bool>>,
    stats: Rc<ShellRenderStats>,
    caption_windows: Cell<Option<[Option<NativeWindow>; 4]>>,
    sidebar: SurfaceWindow,
    toolbar: SurfaceWindow,
    sidebar_reveal: SurfaceWindow,
    toolbar_reveal: SurfaceWindow,
    library: SurfaceWindow,
    /// The part of the Library's window that takes the pointer.
    #[cfg(target_os = "linux")]
    library_input: Cell<Option<(gpui::WindowId, Rect)>>,
    onboarding: SurfaceWindow,
    start_page: SurfaceWindow,
    /// The chat above and below the browser's answers.
    chat_top: SurfaceWindow,
    chat_bottom: SurfaceWindow,
    /// Between the page and the chat, over both where they meet.
    chat_edge: SurfaceWindow,
}

impl SteadySurfaces {
    pub(super) fn mount(
        frame: NativeWindow,
        shell_id: crate::registry::ShellId,
        session: &Entity<ShellSession>,
        input: &Rc<InputState>,
        snapshot: &Rc<RefCell<ShellSnapshot>>,
        alive: &Rc<Cell<bool>>,
        stats: &Rc<ShellRenderStats>,
    ) -> io::Result<Rc<Self>> {
        let dpi = platform::window_dpi(frame);
        if dpi == 0 || platform::BASE_DPI == 0 {
            return Err(io::Error::other("the host frame has no DPI"));
        }
        let surfaces = Rc::new(Self {
            frame_shown: Cell::new(platform::window_visible(frame)),
            opening_with_frame: Cell::new(false),
            frame,
            input: Rc::clone(input),
            shell_id,
            session: session.downgrade(),
            snapshot: Rc::clone(snapshot),
            alive: Rc::clone(alive),
            stats: Rc::clone(stats),
            caption_windows: Cell::new(None),
            sidebar: SurfaceWindow::new(ChromeSurface::Sidebar, false),
            toolbar: SurfaceWindow::new(ChromeSurface::Toolbar, false),
            sidebar_reveal: SurfaceWindow::new(ChromeSurface::SidebarReveal, true),
            toolbar_reveal: SurfaceWindow::new(ChromeSurface::ToolbarReveal, true),
            library: SurfaceWindow::new(ChromeSurface::Library, true),
            #[cfg(target_os = "linux")]
            library_input: Cell::new(None),
            onboarding: SurfaceWindow::new(ChromeSurface::Onboarding, false),
            start_page: SurfaceWindow::new(ChromeSurface::StartPage, false),
            chat_top: SurfaceWindow::new(ChromeSurface::Chat(ChatPart::Top), false),
            chat_bottom: SurfaceWindow::new(ChromeSurface::Chat(ChatPart::Bottom), false),
            chat_edge: SurfaceWindow::new(ChromeSurface::Chat(ChatPart::Edge), false),
        });
        Ok(surfaces)
    }

    fn open_if_needed(
        self: &Rc<Self>,
        window: &SurfaceWindow,
        region: Rect,
        visibility: SurfaceVisibility,
        at_once: bool,
        cx: Option<&mut App>,
    ) {
        if visibility != SurfaceVisibility::Show
            || !self.frame_shown.get()
            || region.is_empty()
            || window.window.get().is_some()
            || window.opening.get()
            || !self.alive.get()
        {
            return;
        }
        let (Some(cx), Some(session)) = (cx, self.session.upgrade()) else {
            return;
        };
        let mount = MountContext {
            frame: self.frame,
            shell_id: self.shell_id,
            owner: self,
            session: &session,
            input: &self.input,
            snapshot: &self.snapshot,
            alive: &self.alive,
            stats: &self.stats,
        };
        if let Err(error) = window.open(&mount, region, at_once, cx) {
            logging::write(
                Level::Error,
                &format!(
                    "embed: opening {:?} child window failed: {error}",
                    window.kind
                ),
            );
        }
    }

    /// Opens the surfaces the first layout shows, just before the browser
    /// window appears, so that it appears with its chrome drawn. Opening them
    /// in tasks would queue each step behind the browser's own startup work.
    pub(super) fn open_with_frame(self: &Rc<Self>, app: &ApplicationHandle) {
        if self.frame_shown.replace(true) {
            return;
        }
        let layout = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        // A frame shown from inside one of our own calls opens its surfaces
        // with the next layout instead.
        self.opening_with_frame.set(true);
        let opened = reentrancy::with_app_update(app, |cx| {
            for (window, region, visibility) in self.targets(layout) {
                self.open_if_needed(window, region, visibility, true, Some(&mut *cx));
            }
        });
        self.opening_with_frame.set(false);
        if opened.is_some() {
            let layout = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
            self.place(layout, None);
        }
    }

    /// Whether the browser window is on screen without having announced it.
    ///
    /// Windows announces every way of showing a window except setting its
    /// visible style bit, and a shell that isn't presented hears nothing at
    /// all. Without this check such a shell would never open a surface.
    #[cfg(windows)]
    #[must_use]
    pub(super) fn missed_frame(&self) -> bool {
        !self.frame_shown.get() && platform::window_visible(self.frame)
    }

    /// Closes every surface, because the window they belong to lost its role.
    #[cfg(target_os = "linux")]
    pub(super) fn detach_frame(&self, cx: &mut App) {
        self.frame_shown.set(false);
        self.close(cx);
    }

    /// Closes the Library's window, unless the panel is in use again. The next
    /// opening creates it anew.
    fn close_unused_library(&self, cx: &mut App) {
        if !self.library.desired_visible.get() && !self.library.placed.get().visible {
            self.library.close(cx);
        }
    }

    /// Starts or calls off the wait after which windows that `layout` has no
    /// use for close. Each holds drawing buffers of its own.
    #[cfg(windows)]
    fn follow_unused(self: &Rc<Self>, layout: SurfacePlacement, mut cx: Option<&mut App>) {
        for window in [
            &self.sidebar,
            &self.toolbar,
            &self.sidebar_reveal,
            &self.toolbar_reveal,
            &self.start_page,
            &self.chat_top,
            &self.chat_bottom,
            &self.chat_edge,
        ] {
            if window.window.get().is_none() || !layout.unused(window.kind) {
                window.idle.take();
            } else if window.idle.borrow().is_none()
                && let Some(cx) = cx.as_deref_mut()
            {
                let owner = Rc::downgrade(self);
                let kind = window.kind;
                let wait = cx.spawn(async move |cx: &mut AsyncApp| {
                    cx.background_executor().timer(UNUSED_KEPT).await;
                    cx.update(|cx| {
                        if let Some(surfaces) = owner.upgrade() {
                            surfaces.close_unused(kind, cx);
                        }
                    });
                });
                window.idle.replace(Some(wait));
            }
        }
    }

    /// Closes a window the layout still has no use for.
    #[cfg(windows)]
    fn close_unused(&self, kind: ChromeSurface, cx: &mut App) {
        let window = self.surface(kind);
        if let Some(wait) = window.idle.take() {
            // This is that task, which ends here by itself.
            wait.detach();
        }
        let layout = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        if layout.unused(kind) && !window.desired_visible.get() && !window.placed.get().visible {
            window.close(cx);
        }
    }

    /// Leaves the pointer beside the Library's panel to the page, which shows
    /// there (`beside_library` on Windows).
    #[cfg(target_os = "linux")]
    fn shape_library(&self, layout: SurfacePlacement, cx: &mut App) {
        let Some(window) = self.library.window.get() else {
            return;
        };
        let panel = Rect {
            x: layout.library_panel.x - layout.library.x,
            y: layout.library_panel.y - layout.library.y,
            ..layout.library_panel
        };
        let shape = Some((window.window_id(), panel));
        if !layout.library_shown || self.library_input.get() == shape {
            return;
        }
        let shaped = window.update(cx, |_, window, _| {
            window.set_input_region(Some(&[Bounds::new(
                point(px(panel.x), px(panel.y)),
                size(px(panel.width), px(panel.height)),
            )]));
        });
        if shaped.is_ok() {
            self.library_input.set(shape);
        }
    }

    /// Every surface in opening order.
    fn targets(&self, layout: SurfacePlacement) -> [SurfaceTarget<'_>; 10] {
        let steady_sidebar =
            if layout.presented && layout.sidebar_visible && !layout.sidebar_overlays {
                (layout.sidebar, SurfaceVisibility::Show)
            } else if layout.leaves(ChromeSurface::Sidebar) {
                layout.stay()
            } else {
                (layout.sidebar, SurfaceVisibility::Hide)
            };
        let steady_toolbar =
            if layout.presented && layout.toolbar_visible && !layout.toolbar_overlays {
                SurfaceVisibility::Show
            } else {
                SurfaceVisibility::Hide
            };
        let reveal_sidebar = if layout.leaves(ChromeSurface::SidebarReveal) {
            layout.stay()
        } else {
            (
                layout.sidebar_island,
                reveal_visibility(
                    layout.presented,
                    layout.sidebar_overlays,
                    layout.sidebar_visible,
                    layout.sidebar_island,
                ),
            )
        };
        let (reveal_toolbar_region, reveal_toolbar) = if layout.caption_bar {
            (
                layout.caption_strip,
                reveal_visibility(layout.presented, true, true, layout.caption_strip),
            )
        } else if layout.caption_bar_overlay && !layout.toolbar_overlays {
            (
                Rect::default(),
                if layout.presented {
                    SurfaceVisibility::HoldForRetract
                } else {
                    SurfaceVisibility::Hide
                },
            )
        } else {
            (
                layout.toolbar_island,
                reveal_visibility(
                    layout.presented,
                    layout.toolbar_overlays,
                    layout.toolbar_visible,
                    layout.toolbar_island,
                ),
            )
        };
        let library =
            reveal_visibility(layout.presented, true, layout.library_shown, layout.library);
        let onboarding = if layout.presented && layout.onboarding {
            SurfaceVisibility::Show
        } else {
            SurfaceVisibility::Hide
        };
        let covering = |window, region| (window, region, layout.wherever_placed(region));
        [
            (&self.sidebar, steady_sidebar.0, steady_sidebar.1),
            (&self.toolbar, layout.toolbar, steady_toolbar),
            covering(&self.start_page, layout.start_page),
            covering(&self.chat_top, layout.chat_top),
            covering(&self.chat_bottom, layout.chat_bottom),
            covering(&self.chat_edge, layout.chat_edge),
            (&self.sidebar_reveal, reveal_sidebar.0, reveal_sidebar.1),
            (&self.toolbar_reveal, reveal_toolbar_region, reveal_toolbar),
            (&self.library, layout.library, library),
            (&self.onboarding, layout.client, onboarding),
        ]
    }

    pub(super) fn place(self: &Rc<Self>, layout: SurfacePlacement, mut cx: Option<&mut App>) {
        if self.opening_with_frame.get() {
            return;
        }
        let weak_self = Rc::downgrade(self);
        let scale = if layout.scale_factor.is_finite() && layout.scale_factor > 0.0 {
            layout.scale_factor
        } else {
            1.0
        };
        let targets = self.targets(layout);
        for (window, region, visibility) in targets {
            self.open_if_needed(window, region, visibility, false, cx.as_deref_mut());
        }
        for (window, region, visibility) in targets {
            let cx = cx.as_deref_mut();
            if window.raised || window.kind == ChromeSurface::Sidebar {
                self.place_reveal(window, region, visibility, scale, &weak_self, cx);
            } else {
                window.place(region, visibility, scale, &weak_self, cx);
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(cx) = cx.as_deref_mut() {
            self.shape_library(layout, cx);
        }
        #[cfg(windows)]
        self.follow_unused(layout, cx.as_deref_mut());
        // Setup runs once, so its window goes with it.
        if !layout.onboarding
            && self.onboarding.window.get().is_some()
            && let Some(cx) = cx
        {
            self.onboarding.close(cx);
        }
        self.keep_stacked();
    }

    /// Keeps the SDK caption windows at `HWND_TOP` and every chrome surface
    /// directly below them, so all chrome surfaces stay above the page's
    /// compositor and legacy input windows.
    ///
    /// The page's legacy input child calls `SetWindowPos(hwnd, nullptr, ...,
    /// SWP_NOREDRAW)` without `SWP_NOZORDER` on bounds updates, which raises it
    /// to `HWND_TOP` above both the SDK caption windows and our chrome
    /// surfaces. Raising the SDK caption windows first and then placing the
    /// reveals and steady surfaces directly below them restores the full top
    /// prefix while issuing zero `SetWindowPos` calls when already in order.
    ///
    /// Every page adds windows below the chrome, so this looks no further than
    /// the last caption window it knows and the last surface. A caption window
    /// that isn't known and sits deeper takes [`Self::restack_all`].
    pub(super) fn restack(&self) {
        #[cfg(not(target_os = "linux"))]
        {
            // Nothing is open before the frame shows, and showing it restacks.
            if !self.frame_shown.get() {
                return;
            }
            let known = self.caption_windows.get().unwrap_or_default();
            let knows_captions = known.iter().any(Option::is_some);
            let mut awaited = self.stack_order(known).count();
            let mut sdk = [None; 4];
            let mut sdk_len = 0usize;
            let mut child = platform::first_child(self.frame);
            while let Some(current) = child.filter(|current| !platform::window_invalid(*current)) {
                if self.stack_order([None; 4]).any(|own| own == current) {
                    awaited = awaited.saturating_sub(1);
                } else if platform::native_titlebar::is_sdk_caption_window(current) {
                    if known.contains(&Some(current)) {
                        awaited = awaited.saturating_sub(1);
                    }
                    if let Some(slot) = sdk.get_mut(sdk_len) {
                        *slot = Some(current);
                        sdk_len += 1;
                    }
                }
                if knows_captions && awaited == 0 {
                    break;
                }
                child = platform::next_sibling(current);
            }
            self.caption_windows.set(Some(sdk));
            self.apply_stack(sdk);
        }
        #[cfg(target_os = "linux")]
        if let Err(error) = platform::stack_surfaces(self.frame, self.stack_order([None; 4])) {
            logging::write(
                Level::Error,
                &format!("embed: stacking the chrome surfaces failed: {error}"),
            );
        }
    }

    /// Restacks after looking for the SDK's caption windows among every window
    /// in the frame.
    #[cfg(windows)]
    pub(super) fn restack_all(&self) {
        self.caption_windows.set(None);
        self.restack();
    }

    /// Restores the order after a layout, where only the page or a surface
    /// that just opened can have disturbed it.
    pub(super) fn keep_stacked(&self) {
        if cfg!(target_os = "linux") {
            self.restack();
        } else {
            self.restack_if_needed();
        }
    }

    /// The frequent pointer path checks the live z-order prefix without
    /// enumerating every page window or asking for any window class names.
    pub(super) fn restack_if_needed(&self) {
        if cfg!(target_os = "linux") {
            // Only this module orders its surfaces there.
            return;
        }
        if let Some(sdk) = self.caption_windows.get() {
            let mut child = platform::first_child(self.frame);
            for expected in self.stack_order(sdk) {
                if child != Some(expected) {
                    self.restack();
                    return;
                }
                child = platform::next_sibling(expected);
            }
        } else {
            self.restack();
        }
    }

    fn stack_order(
        &self,
        sdk: [Option<NativeWindow>; 4],
    ) -> impl Iterator<Item = NativeWindow> + use<> {
        sdk.into_iter()
            .chain([
                self.onboarding.hwnd.get(),
                self.library.hwnd.get(),
                self.toolbar_reveal.hwnd.get(),
                self.sidebar_reveal.hwnd.get(),
                self.toolbar.hwnd.get(),
                self.sidebar.hwnd.get(),
                self.chat_edge.hwnd.get(),
                self.chat_top.hwnd.get(),
                self.chat_bottom.hwnd.get(),
                self.start_page.hwnd.get(),
            ])
            .flatten()
    }

    fn apply_stack(&self, sdk: [Option<NativeWindow>; 4]) {
        // `None` stands for the top of the sibling order (`HWND_TOP`).
        let mut after: Option<NativeWindow> = None;
        for hwnd in self.stack_order(sdk) {
            let previous = platform::previous_sibling(hwnd);
            if previous != after {
                let stacked = platform::stack_after(hwnd, after);
                if let Err(error) = stacked {
                    logging::write(
                        Level::Error,
                        &format!("embed: stacking a steady surface failed: {error}"),
                    );
                    return;
                }
            }
            after = Some(hwnd);
        }
    }

    fn place_reveal(
        &self,
        window: &SurfaceWindow,
        region: Rect,
        visibility: SurfaceVisibility,
        scale: f32,
        owner: &Weak<SteadySurfaces>,
        cx: Option<&mut App>,
    ) {
        match visibility {
            SurfaceVisibility::Show => {
                self.input.set_reveal_retracting(window.kind, false);
                window.place(region, visibility, scale, owner, cx);
            }
            SurfaceVisibility::HoldForRetract => {
                if window.placed.get().visible {
                    self.input.set_reveal_retracting(window.kind, true);
                }
                window.place(region, visibility, scale, owner, cx);
            }
            SurfaceVisibility::Hide => {
                let was_retracting = self.input.reveal_retracting(window.kind);
                window.place(region, visibility, scale, owner, cx);
                if was_retracting {
                    self.input.set_reveal_retracting(window.kind, false);
                    self.input.queue_focus_return();
                }
            }
        }
    }

    const fn surface(&self, kind: ChromeSurface) -> &SurfaceWindow {
        match kind {
            ChromeSurface::Sidebar => &self.sidebar,
            ChromeSurface::Toolbar => &self.toolbar,
            ChromeSurface::SidebarReveal => &self.sidebar_reveal,
            ChromeSurface::ToolbarReveal => &self.toolbar_reveal,
            ChromeSurface::Library => &self.library,
            ChromeSurface::Onboarding => &self.onboarding,
            ChromeSurface::StartPage => &self.start_page,
            ChromeSurface::Chat(ChatPart::Top) => &self.chat_top,
            ChromeSurface::Chat(ChatPart::Bottom) => &self.chat_bottom,
            ChromeSurface::Chat(ChatPart::Edge) => &self.chat_edge,
        }
    }

    #[must_use]
    pub(super) fn surface_hwnd(&self, kind: ChromeSurface) -> Option<NativeWindow> {
        self.surface(kind).hwnd.get()
    }

    /// The window of a surface that is on screen.
    #[must_use]
    pub(super) fn shown(
        &self,
        kind: ChromeSurface,
    ) -> Option<(NativeWindow, WindowHandle<ChromeRoot>)> {
        let surface = self.surface(kind);
        if !surface.placed.get().visible {
            return None;
        }
        Some((surface.hwnd.get()?, surface.window.get()?))
    }

    /// Takes the focus rectangle off the controls of the bars and the chat.
    pub(super) fn release_keyboard(&self, cx: &mut App) {
        for surface in [
            &self.sidebar,
            &self.toolbar,
            &self.sidebar_reveal,
            &self.toolbar_reveal,
            &self.chat_top,
            &self.chat_bottom,
        ] {
            let Some(window) = surface.window.get() else {
                continue;
            };
            if let Err(error) = window.update(cx, |root, window, cx| root.release_focus(window, cx))
            {
                logging::write(
                    Level::Error,
                    &format!(
                        "embed: releasing {:?} keyboard focus failed: {error:#}",
                        surface.kind
                    ),
                );
            }
        }
    }

    /// Whether the toolbar reveal has finished sliding in and stays shown.
    /// `None` while its root is mid-update and can't be read.
    #[must_use]
    pub(super) fn toolbar_reveal_settled(&self, cx: &App) -> Option<bool> {
        let Some(window) = self.toolbar_reveal.window.get() else {
            return Some(false);
        };
        window.read(cx).ok().map(ChromeRoot::reveal_settled_shown)
    }

    #[must_use]
    pub(super) fn any_steady_window(&self) -> Option<AnyWindowHandle> {
        if self.sidebar.placed.get().visible
            && let Some(window) = self.sidebar.window.get()
        {
            return Some(window.into());
        }
        if self.toolbar.placed.get().visible
            && let Some(window) = self.toolbar.window.get()
        {
            return Some(window.into());
        }
        None
    }

    pub(super) fn close(&self, cx: &mut App) {
        self.input
            .set_reveal_retracting(ChromeSurface::ToolbarReveal, false);
        self.input
            .set_reveal_retracting(ChromeSurface::SidebarReveal, false);
        self.input
            .set_reveal_retracting(ChromeSurface::Sidebar, false);
        self.input
            .set_reveal_retracting(ChromeSurface::Library, false);
        self.onboarding.close(cx);
        self.start_page.close(cx);
        self.chat_top.close(cx);
        self.chat_bottom.close(cx);
        self.chat_edge.close(cx);
        self.library.close(cx);
        self.toolbar_reveal.close(cx);
        self.sidebar_reveal.close(cx);
        self.toolbar.close(cx);
        self.sidebar.close(cx);
    }
}

fn log_open_failure(kind: ChromeSurface, error: &dyn std::fmt::Display) {
    logging::write(
        Level::Error,
        &format!("embed: opening {kind:?} child window failed: {error:#}"),
    );
}

const fn reveal_visibility(
    presented: bool,
    overlays: bool,
    visible: bool,
    island: Rect,
) -> SurfaceVisibility {
    if !presented || !overlays || island.is_empty() {
        SurfaceVisibility::Hide
    } else if visible {
        SurfaceVisibility::Show
    } else {
        SurfaceVisibility::HoldForRetract
    }
}

fn surface_revealed(snapshot: &ShellSnapshot, kind: ChromeSurface) -> bool {
    let layout = &snapshot.layout;
    match kind {
        ChromeSurface::SidebarReveal => {
            snapshot.presented
                && layout.sidebar_overlays
                && layout.sidebar_visible
                && !layout.sidebar_island.is_empty()
        }
        ChromeSurface::ToolbarReveal => {
            let caption_bar = layout.toolbar_layout == ToolbarLayout::Single
                && !layout.caption_strip.is_empty()
                && !snapshot.fullscreen()
                && !layout.quick;
            snapshot.presented
                && (caption_bar
                    || (layout.toolbar_overlays
                        && layout.toolbar_visible
                        && !layout.toolbar_island.is_empty()))
        }
        ChromeSurface::Library => snapshot.presented && snapshot.library_shown,
        ChromeSurface::Sidebar
        | ChromeSurface::Toolbar
        | ChromeSurface::Onboarding
        | ChromeSurface::StartPage
        | ChromeSurface::Chat(_) => false,
    }
}

fn hide_surface(
    hwnd_slot: &Cell<Option<NativeWindow>>,
    placed_slot: &Cell<PlacedSurface>,
    desired_visible: &Cell<bool>,
    show_serial: &Cell<u64>,
) {
    desired_visible.set(false);
    show_serial.set(show_serial.get().wrapping_add(1));
    let Some(hwnd) = hwnd_slot.get() else {
        return;
    };
    let prev = placed_slot.get();
    if prev.visible {
        platform::hide_window(hwnd);
        placed_slot.set(PlacedSurface {
            visible: false,
            rect: prev.rect,
        });
    }
}

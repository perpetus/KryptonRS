//! Steady and compact reveal child GPUI surfaces mounted on the host frame.

#![expect(
    unsafe_code,
    reason = "places and hides patch-0007 hosted child HWNDs from ShellLayout"
)]

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    io,
    rc::{Rc, Weak},
};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Entity, Subscription, Window, WindowHandle, point, px,
    size,
};
use kr_core::{core::geometry::Rect, model::layout::ToolbarLayout};
use kr_shell::{ChromeRoot, ChromeRootEvent, ChromeSurface, ShellSession, mount_chrome};
use log::Level;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GW_CHILD, GW_HWNDNEXT, GW_HWNDPREV, GetWindow, HWND_TOP, SW_HIDE, SW_SHOWNA,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
            USER_DEFAULT_SCREEN_DPI,
        },
    },
};

use crate::{
    hosted_window::hosted_options,
    logging,
    native_input::{InputState, SurfaceKind, SurfaceRegistration},
    native_titlebar::is_sdk_caption_window,
    snapshot::ShellSnapshot,
    stats::ShellRenderStats,
    url_drop_target,
};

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
    toolbar_visible: bool,
    toolbar_overlays: bool,
    toolbar: Rect,
    toolbar_island: Rect,
    /// Only Sidebar's revealed top strip borrows `toolbar_reveal`
    /// (`shell_view.cpp:623-631, 710-715`).
    caption_bar: bool,
    caption_bar_overlay: bool,
    caption_strip: Rect,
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
            toolbar_visible: layout.toolbar_visible,
            toolbar_overlays: layout.toolbar_overlays,
            toolbar: layout.toolbar,
            toolbar_island: layout.toolbar_island,
            caption_bar,
            caption_bar_overlay: single_caption_overlay,
            caption_strip: layout.caption_strip,
        }
    }
}

struct MountContext<'a> {
    frame: HWND,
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
    hwnd: Rc<Cell<Option<HWND>>>,
    window: Rc<Cell<Option<WindowHandle<ChromeRoot>>>>,
    registration: Rc<RefCell<Option<SurfaceRegistration>>>,
    subscription: Rc<RefCell<Option<Subscription>>>,
    placed: Rc<Cell<PlacedSurface>>,
    desired_visible: Rc<Cell<bool>>,
    show_serial: Rc<Cell<u64>>,
    show_task: RefCell<Option<gpui::Task<()>>>,
}

impl SurfaceWindow {
    fn new(kind: ChromeSurface, raised: bool) -> Self {
        Self {
            kind,
            raised,
            hwnd: Rc::new(Cell::new(None)),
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
        }
    }

    fn open(&self, mount: &MountContext<'_>, cx: &mut App) -> io::Result<()> {
        let mut options = hosted_options(
            mount.frame,
            Bounds::new(point(px(0.0), px(0.0)), size(px(1.0), px(1.0))),
        )?;
        options.show = false;

        let kind = self.kind;
        let raised = self.raised;
        let surface_session = mount.session.clone();
        let hwnd_slot = Rc::clone(&self.hwnd);
        let reg_slot = Rc::clone(&self.registration);
        let mount_frame = mount.frame;
        let mount_shell_id = mount.shell_id;
        let input_state = Rc::clone(mount.input);
        let frame_stats = Rc::clone(mount.stats);
        let frame_placed = Rc::clone(&self.placed);

        let open = cx.open_window(options, move |window, cx| {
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
            window.set_frame_presented_callback(Some(Box::new(move |elapsed| {
                frame_stats.record_frame(elapsed, frame_placed.get().visible);
            })));
            mount_chrome(&surface_session, kind, window, cx)
        });

        let window_slot = Rc::clone(&self.window);
        let sub_slot = Rc::clone(&self.subscription);
        let hwnd_slot = Rc::clone(&self.hwnd);
        let placed_slot = Rc::clone(&self.placed);
        let desired_slot = Rc::clone(&self.desired_visible);
        let serial_slot = Rc::clone(&self.show_serial);
        let surfaces = Rc::clone(mount.owner);
        let snap = Rc::clone(mount.snapshot);
        let shell_alive = Rc::clone(mount.alive);
        let input_for_hide = Rc::clone(mount.input);
        cx.spawn(async move |cx: &mut AsyncApp| match open.await {
            Ok(window) => {
                if !shell_alive.get() {
                    let _closed = window.update(cx, |_, window, _| window.remove_window());
                    return;
                }
                if raised {
                    match window.entity(cx) {
                        Ok(root) => {
                            let snap_for_hide = Rc::clone(&snap);
                            let sub = cx.subscribe(&root, move |_, event: &ChromeRootEvent, _| {
                                let ChromeRootEvent::RevealSettled { visible } = *event;
                                if visible {
                                    // The caption buttons wait for the strip's
                                    // slide (`shell_view.cpp:4048-4061`).
                                    if kind == ChromeSurface::ToolbarReveal {
                                        crate::spike::on_toolbar_reveal_settled(mount_shell_id);
                                    }
                                    return;
                                }
                                if surface_revealed(&snap_for_hide.borrow(), kind) {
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
                            crate::popup_backdrop::warm_up(
                                kr_core::model::appearance::MenuMaterialKind::Default,
                                cx,
                            );
                        });
                    });
                }
                let placement = SurfacePlacement::from_snapshot(&snap.borrow());
                cx.update(|cx| {
                    surfaces.place(placement, Some(cx));
                });
            }
            Err(error) => logging::write(
                Level::Error,
                &format!("embed: opening {kind:?} child window failed: {error:#}"),
            ),
        })
        .detach();
        Ok(())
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
            // SAFETY: The hosted child is owned on this UI thread and placed in parent-client pixels.
            let placed = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    left,
                    top,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )
            };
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
                    // SAFETY: Runs outside any `App` lease on the owning UI thread;
                    // `ShowWindow(SW_SHOWNA)` fires `WM_SHOWWINDOW` -> `draw_window`.
                    let _was_visible = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
                    let now = placed.get();
                    placed.set(PlacedSurface {
                        visible: true,
                        rect: now.rect,
                    });
                    if let Some(surfaces) = weak_owner.upgrade() {
                        surfaces.restack();
                    }
                });
                *self.show_task.borrow_mut() = Some(task);
            } else {
                // SAFETY: Outside an `App` lease; `ShowWindow(SW_SHOWNA)` fires `WM_SHOWWINDOW`.
                let _was_visible = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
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
    }
}

pub(super) struct SteadySurfaces {
    frame: HWND,
    input: Rc<InputState>,
    sidebar: SurfaceWindow,
    toolbar: SurfaceWindow,
    sidebar_reveal: SurfaceWindow,
    toolbar_reveal: SurfaceWindow,
}

impl SteadySurfaces {
    #[expect(
        clippy::too_many_arguments,
        reason = "each surface shares the shell's frame, session, input, snapshot, lifetime and stats"
    )]
    pub(super) fn mount(
        frame: HWND,
        shell_id: crate::registry::ShellId,
        session: &Entity<ShellSession>,
        input: &Rc<InputState>,
        snapshot: &Rc<RefCell<ShellSnapshot>>,
        alive: &Rc<Cell<bool>>,
        stats: &Rc<ShellRenderStats>,
        cx: &mut App,
    ) -> io::Result<Rc<Self>> {
        // SAFETY: The host frame is live on the calling UI thread.
        let dpi = unsafe { GetDpiForWindow(frame) };
        if dpi == 0 || USER_DEFAULT_SCREEN_DPI == 0 {
            return Err(io::Error::other("the host frame has no DPI"));
        }
        let surfaces = Rc::new(Self {
            frame,
            input: Rc::clone(input),
            sidebar: SurfaceWindow::new(ChromeSurface::Sidebar, false),
            toolbar: SurfaceWindow::new(ChromeSurface::Toolbar, false),
            sidebar_reveal: SurfaceWindow::new(ChromeSurface::SidebarReveal, true),
            toolbar_reveal: SurfaceWindow::new(ChromeSurface::ToolbarReveal, true),
        });
        let mount = MountContext {
            frame,
            shell_id,
            owner: &surfaces,
            session,
            input,
            snapshot,
            alive,
            stats,
        };
        surfaces.sidebar.open(&mount, cx)?;
        surfaces.toolbar.open(&mount, cx)?;
        surfaces.sidebar_reveal.open(&mount, cx)?;
        surfaces.toolbar_reveal.open(&mount, cx)?;
        Ok(surfaces)
    }

    pub(super) fn place(self: &Rc<Self>, layout: SurfacePlacement, mut cx: Option<&mut App>) {
        let weak_self = Rc::downgrade(self);
        let scale = if layout.scale_factor.is_finite() && layout.scale_factor > 0.0 {
            layout.scale_factor
        } else {
            1.0
        };
        let steady_sidebar =
            if layout.presented && layout.sidebar_visible && !layout.sidebar_overlays {
                SurfaceVisibility::Show
            } else {
                SurfaceVisibility::Hide
            };
        let steady_toolbar =
            if layout.presented && layout.toolbar_visible && !layout.toolbar_overlays {
                SurfaceVisibility::Show
            } else {
                SurfaceVisibility::Hide
            };
        let reveal_sidebar = reveal_visibility(
            layout.presented,
            layout.sidebar_overlays,
            layout.sidebar_visible,
            layout.sidebar_island,
        );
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
        self.sidebar.place(
            layout.sidebar,
            steady_sidebar,
            scale,
            &weak_self,
            cx.as_deref_mut(),
        );
        self.toolbar.place(
            layout.toolbar,
            steady_toolbar,
            scale,
            &weak_self,
            cx.as_deref_mut(),
        );
        self.place_reveal(
            &self.sidebar_reveal,
            layout.sidebar_island,
            reveal_sidebar,
            scale,
            &weak_self,
            cx.as_deref_mut(),
        );
        self.place_reveal(
            &self.toolbar_reveal,
            reveal_toolbar_region,
            reveal_toolbar,
            scale,
            &weak_self,
            cx,
        );
        self.restack();
    }

    /// Keeps the SDK caption windows at `HWND_TOP` and every chrome surface
    /// directly below them, so all chrome surfaces stay above the page's
    /// compositor and legacy input HWNDs (`Chrome_RenderWidgetHostHWND`).
    ///
    /// The page's legacy input child calls `SetWindowPos(hwnd, nullptr, ...,
    /// SWP_NOREDRAW)` without `SWP_NOZORDER` on bounds updates, which raises it
    /// to `HWND_TOP` above both the SDK caption windows and our chrome
    /// surfaces. Raising the SDK caption windows first and then placing the
    /// reveals and steady surfaces directly below them restores the full top
    /// prefix while issuing zero `SetWindowPos` calls when already in order.
    pub(super) fn restack(&self) {
        let mut sdk = [None; 4];
        let mut sdk_len = 0usize;
        // SAFETY: Enumerates the live frame's children on its UI thread.
        let mut child = unsafe { GetWindow(self.frame, GW_CHILD) }.ok();
        while let Some(current) = child.filter(|current| !current.is_invalid()) {
            if is_sdk_caption_window(current)
                && let Some(slot) = sdk.get_mut(sdk_len)
            {
                *slot = Some(current);
                sdk_len += 1;
            }
            // SAFETY: Advances through the sibling list on the frame's UI thread.
            child = unsafe { GetWindow(current, GW_HWNDNEXT) }.ok();
        }
        // `None` stands for the top of the sibling order (`HWND_TOP`).
        let mut after: Option<HWND> = None;
        for hwnd in sdk
            .into_iter()
            .chain([
                self.toolbar_reveal.hwnd.get(),
                self.sidebar_reveal.hwnd.get(),
                self.toolbar.hwnd.get(),
                self.sidebar.hwnd.get(),
            ])
            .flatten()
        {
            // SAFETY: Read-only sibling query of a live child on this UI thread.
            let previous = unsafe { GetWindow(hwnd, GW_HWNDPREV) }
                .ok()
                .filter(|prev| !prev.is_invalid());
            if previous != after {
                // SAFETY: The child is owned on this UI thread; only its sibling order changes.
                let stacked = unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(after.unwrap_or(HWND_TOP)),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )
                };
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

    #[must_use]
    pub(super) fn surface_hwnd(&self, kind: ChromeSurface) -> Option<HWND> {
        match kind {
            ChromeSurface::Sidebar => self.sidebar.hwnd.get(),
            ChromeSurface::Toolbar => self.toolbar.hwnd.get(),
            ChromeSurface::SidebarReveal => self.sidebar_reveal.hwnd.get(),
            ChromeSurface::ToolbarReveal => self.toolbar_reveal.hwnd.get(),
            ChromeSurface::Onboarding => None,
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
        self.toolbar_reveal.close(cx);
        self.sidebar_reveal.close(cx);
        self.toolbar.close(cx);
        self.sidebar.close(cx);
    }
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
        ChromeSurface::Sidebar | ChromeSurface::Toolbar | ChromeSurface::Onboarding => false,
    }
}

fn hide_surface(
    hwnd_slot: &Cell<Option<HWND>>,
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
        // SAFETY: The hosted child stays on this UI thread and hides without activation.
        let _was_visible = unsafe { ShowWindow(hwnd, SW_HIDE) };
        placed_slot.set(PlacedSurface {
            visible: false,
            rect: prev.rect,
        });
    }
}

fn native_handle(window: &Window) -> Option<HWND> {
    let raw = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut c_void))
}

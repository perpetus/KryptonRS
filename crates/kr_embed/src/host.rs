//! Host implementation of `kr_shell::ShellHost` for embedded browser frames.

#![expect(
    unsafe_code,
    reason = "places and shows the non-activating 1x1 popup anchor child HWND"
)]

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    ffi::c_void,
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Context, IntoElement, Render, Window, WindowHandle,
    div, point, px, size,
};
use kr_core::{core::geometry::Rect, layout::window_buttons::WindowButtonTargets};
use kr_shell::{PopupAnchorCallback, ShellHost, TextInputSurface, ToolWindowKind};
use log::Level;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{COLORREF, HWND, POINT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TRANSPARENT,
    },
};

use crate::{
    browser_abi::BrowserCallbacks,
    hosted_window::hosted_options,
    logging,
    native_input::{InputState, SurfaceKind, SurfaceRegistration},
    snapshot::ShellSnapshot,
    surfaces::SteadySurfaces,
    tool_window::{ToolWindowConfig, ToolWindowHandle, apply_tool_titlebar_theme},
};

struct PopupAnchorView;

impl Render for PopupAnchorView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

#[derive(Default)]
struct PopupAnchorState {
    hwnd: Option<HWND>,
    window: Option<WindowHandle<PopupAnchorView>>,
    registration: Option<SurfaceRegistration>,
    opening: bool,
    visible: bool,
    pending_hide: bool,
    pending: VecDeque<PopupAnchorCallback>,
}

/// Bridges `kr_shell`'s tool windows and hidden-chrome popup anchor requests
/// to the embedded browser frame.
pub(super) struct EmbedHost {
    id: crate::registry::ShellId,
    frame: HWND,
    theme_owner: Cell<Option<gpui::EntityId>>,
    host: Rc<BrowserCallbacks>,
    input: Rc<InputState>,
    snapshot: Rc<RefCell<ShellSnapshot>>,
    surfaces: RefCell<Option<Rc<SteadySurfaces>>>,
    popups: RefCell<HashMap<usize, SurfaceRegistration>>,
    tool_windows: RefCell<HashMap<ToolWindowKind, ToolWindowHandle>>,
    active_popup: Cell<Option<HWND>>,
    page_share: RefCell<Option<kr_platform_win::PageShare>>,
    alive: Rc<Cell<bool>>,
    popup_anchor: Rc<RefCell<PopupAnchorState>>,
}

impl EmbedHost {
    pub(super) fn new(
        id: crate::registry::ShellId,
        frame: HWND,
        host: Rc<BrowserCallbacks>,
        input: Rc<InputState>,
        snapshot: Rc<RefCell<ShellSnapshot>>,
        alive: Rc<Cell<bool>>,
    ) -> Self {
        Self {
            id,
            frame,
            theme_owner: Cell::new(None),
            host,
            input,
            snapshot,
            surfaces: RefCell::new(None),
            popups: RefCell::new(HashMap::new()),
            tool_windows: RefCell::new(HashMap::new()),
            active_popup: Cell::new(None),
            page_share: RefCell::new(None),
            alive,
            popup_anchor: Rc::new(RefCell::new(PopupAnchorState::default())),
        }
    }

    pub(super) fn bind_theme_owner(&self, owner: gpui::EntityId) {
        self.theme_owner.set(Some(owner));
    }

    pub(super) fn attach_surfaces(&self, surfaces: Rc<SteadySurfaces>) {
        *self.surfaces.borrow_mut() = Some(surfaces);
    }

    pub(super) fn hide_popup_anchor(&self) {
        self.popup_anchor.borrow_mut().pending.clear();
        let has_open_menu = self.snapshot.borrow().menu_id.is_some();
        if self.input.has_grabbing_popup() || has_open_menu {
            // Keep the 1x1 popup owner live until the menu/popup finishes hiding
            // (`menu_source_` / `HideMenuSource`, `shell_view.cpp:2596-2631`).
            self.popup_anchor.borrow_mut().pending_hide = true;
            return;
        }
        let (visible, hwnd) = {
            let mut anchor = self.popup_anchor.borrow_mut();
            anchor.pending_hide = false;
            (anchor.visible, anchor.hwnd)
        };
        if visible && let Some(hwnd) = hwnd {
            // SAFETY: The 1x1 anchor stays on this UI thread and hides without activation.
            let _was_visible = unsafe { ShowWindow(hwnd, SW_HIDE) };
            self.popup_anchor.borrow_mut().visible = false;
        }
    }

    pub(super) fn release_popup_anchor_if_idle(&self) {
        if self.input.has_grabbing_popup() || self.snapshot.borrow().menu_id.is_some() {
            return;
        }
        let (visible, pending_hide, hwnd) = {
            let anchor = self.popup_anchor.borrow();
            (anchor.visible, anchor.pending_hide, anchor.hwnd)
        };
        if !visible {
            self.popup_anchor.borrow_mut().pending_hide = false;
            return;
        }
        let presented = self.snapshot.borrow().presented;
        let has_steady = self
            .surfaces
            .borrow()
            .as_ref()
            .is_some_and(|surfaces| surfaces.any_steady_window().is_some());
        if !(pending_hide || !presented || !has_steady) {
            return;
        }
        self.popup_anchor.borrow_mut().pending_hide = false;
        if let Some(hwnd) = hwnd {
            // SAFETY: The 1x1 anchor stays on this UI thread and hides without activation.
            let _was_visible = unsafe { ShowWindow(hwnd, SW_HIDE) };
            self.popup_anchor.borrow_mut().visible = false;
        }
    }

    fn on_popup_visibility_changed(&self, window: &Window, open: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        if open {
            if !self.alive.get() {
                return;
            }
            let key = hwnd.0.addr();
            let registered = self.popups.borrow().contains_key(&key);
            if !registered {
                match SurfaceRegistration::new(hwnd, &self.input, SurfaceKind::GrabbingPopup) {
                    Ok(registration) => {
                        self.popups.borrow_mut().insert(key, registration);
                    }
                    Err(error) => {
                        logging::write(
                            Level::Error,
                            &format!("embed: popup surface registration failed: {error}"),
                        );
                        return;
                    }
                }
            }
            self.popup_anchor.borrow_mut().pending_hide = false;
            self.active_popup.set(Some(hwnd));
            self.input.set_popup_visible(hwnd, true);
        } else {
            if self.active_popup.get() == Some(hwnd) {
                self.active_popup.set(None);
            }
            self.input.set_popup_visible(hwnd, false);
            self.release_popup_anchor_if_idle();
        }
    }

    pub(super) fn on_popup_destroyed(&self, hwnd: HWND) {
        if self.active_popup.get() == Some(hwnd) {
            self.active_popup.set(None);
        }
        let _removed = self.popups.borrow_mut().remove(&hwnd.0.addr());
        self.release_popup_anchor_if_idle();
    }

    pub(super) fn close(&self, cx: &mut App) {
        let share = self.page_share.take();
        drop(share);
        self.active_popup.set(None);
        for (_, handle) in self.tool_windows.borrow_mut().drain() {
            handle.hide();
        }
        self.popups.borrow_mut().clear();
        let (window, _) = {
            let mut anchor = self.popup_anchor.borrow_mut();
            anchor.pending.clear();
            anchor.visible = false;
            anchor.pending_hide = false;
            (anchor.window.take(), anchor.hwnd.take())
        };
        if let Some(window) = window
            && let Err(error) = window.update(cx, |_, window, _| window.remove_window())
        {
            logging::write(
                Level::Error,
                &format!("embed: closing 1x1 popup anchor window failed: {error:#}"),
            );
        }
        self.popup_anchor.borrow_mut().registration = None;
    }

    fn update_caption_input(&self, update: impl FnOnce(&mut ShellSnapshot)) {
        let stale = if let Ok(mut snapshot) = self.snapshot.try_borrow_mut() {
            update(&mut snapshot);
            snapshot.caption_input_stale()
        } else {
            // Snapshot borrows are short and never span a GPUI frame, so this
            // should not happen; the controls stay stale until they change.
            log::warn!("embed: caption controls skipped while the snapshot was borrowed");
            false
        };
        if stale {
            self.input.queue_hover_refresh();
        }
    }

    fn show_anchor_hwnd(&self, hwnd: HWND) {
        let snap = self.snapshot.borrow();
        place_and_show_anchor(hwnd, &snap, &self.popup_anchor);
    }
}

fn place_and_show_anchor(
    hwnd: HWND,
    snap: &ShellSnapshot,
    popup_anchor: &RefCell<PopupAnchorState>,
) {
    let scale = if snap.window.scale_factor.is_finite() && snap.window.scale_factor > 0.0 {
        snap.window.scale_factor
    } else {
        1.0
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "window client coordinates scaled for desktop DPI fit i32 pixels"
    )]
    let px_coord = |value: f32| (value * scale).round() as i32;
    let left = px_coord(snap.window.client.x);
    let top = px_coord(snap.window.client.y);
    // SAFETY: The 1x1 popup anchor is a hosted child owned on this UI thread.
    if let Err(error) = unsafe {
        SetWindowPos(
            hwnd,
            None,
            left,
            top,
            1,
            1,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        )
    } {
        logging::write(
            Level::Error,
            &format!("embed: placing 1x1 popup anchor failed: {error}"),
        );
        return;
    }
    let mut anchor = popup_anchor.borrow_mut();
    anchor.visible = true;
    anchor.pending_hide = false;
}

impl ShellHost for EmbedHost {
    fn interaction_generation(&self) -> Option<u64> {
        Some(self.input.interaction())
    }

    fn sync_theme_backdrops(&self, owner: gpui::EntityId, cx: &mut App) {
        let theme = kr_ui::theme_for_window(Some(owner), cx);
        let dark = theme.appearance == kr_ui::Appearance::Dark;
        let high_contrast = theme.system.high_contrast;
        let updates = {
            let handles = self.tool_windows.borrow();
            [
                ToolWindowKind::Settings,
                ToolWindowKind::TaskManager,
                ToolWindowKind::SitePermissions,
            ]
            .map(|kind| {
                handles
                    .get(&kind)?
                    .prepare_titlebar_theme(dark, high_contrast)
            })
        };
        for (hwnd, dark) in updates.into_iter().flatten() {
            apply_tool_titlebar_theme(hwnd, dark);
        }
        kr_platform_win::winappsdk::sync_window_backdrops(owner, cx);
    }

    fn new_clipboard_link(&self) -> Option<String> {
        kr_platform_win::new_clipboard_link()
    }

    fn can_share_page(&self) -> bool {
        self.alive.get() && kr_platform_win::PageShare::is_supported()
    }

    fn share_page(&self, url: &str, title: &str) {
        let previous = self.page_share.take();
        drop(previous);
        if self.alive.get() {
            match kr_platform_win::PageShare::show(self.frame, url, title) {
                Ok(share) if self.alive.get() => *self.page_share.borrow_mut() = Some(share),
                Ok(_) => {}
                Err(error) => log::warn!("notification: Windows Share failed: {error}"),
            }
        }
    }

    fn drives_compact_reveals(&self) -> bool {
        true
    }

    fn popup_parent_origin(&self, parent: AnyWindowHandle, cx: &mut App) -> Option<(f32, f32)> {
        let frame = self.input.frame();
        cx.update_window(parent, |_, window, _| {
            let hwnd = native_handle(window)?;
            let mut origin = POINT::default();
            // SAFETY: Both windows belong to this UI thread and the point is writable.
            if !unsafe { ClientToScreen(hwnd, &raw mut origin) }.as_bool() {
                return None;
            }
            // SAFETY: The registered frame is live and origin is writable.
            if !unsafe { ScreenToClient(frame, &raw mut origin) }.as_bool() {
                return None;
            }
            let scale = window.scale_factor();
            Some((origin.x as f32 / scale, origin.y as f32 / scale))
        })
        .ok()?
    }

    fn download_file_drag(&self, window: &Window) -> Option<gpui::ExternalFileDrag> {
        let source = native_handle(window)?;
        self.alive
            .get()
            .then(|| self.input.download_file_drag(source))
    }

    fn set_window_buttons(&self, targets: WindowButtonTargets) {
        self.update_caption_input(|snapshot| snapshot.set_window_buttons(targets));
    }

    fn set_caption_controls(&self, controls: Option<&[Rect]>) {
        // Frame hit testing reads the snapshot on every WM_NCHITTEST. The
        // title bar's own regions follow with the next hover refresh.
        self.update_caption_input(|snapshot| snapshot.set_caption_controls(controls));
    }

    fn start_window_move(&self) {
        if self.alive.get() {
            crate::window_move::start(self.frame);
        }
    }

    fn open_tool_window(&self, kind: ToolWindowKind, _cx: &mut App) {
        log::debug!("embed: tool window {kind:?} awaits Phase 8 settings/browser-tools views");
    }

    fn close_tool_window(&self, kind: ToolWindowKind, _cx: &mut App) {
        log::debug!(
            "embed: closing tool window {kind:?} awaits Phase 8 settings/browser-tools views"
        );
    }

    fn set_text_input(&self, surface: Option<TextInputSurface>) {
        if !self.alive.get() {
            return;
        }
        match surface {
            Some(TextInputSurface::Chrome(surface)) => {
                let hwnd = self
                    .surfaces
                    .borrow()
                    .as_ref()
                    .and_then(|surfaces| surfaces.surface_hwnd(surface));
                self.input.enter_text_focus(hwnd);
            }
            Some(TextInputSurface::Popup) => {
                // Grabbing `AnchoredPopup` windows show asynchronously (`show_initially` /
                // `apply_pending_anchored_show`, `window.rs:899-906, 1453-1467`) after
                // `prepare_show` / `CommandBarView::new` schedules `set_text_input`. Pass the
                // popup HWND so Win32 focus is verified/completed after `ShowWindow(SW_SHOW)`.
                self.input.enter_popup_text_focus(self.active_popup.get());
            }
            None => {
                self.input.clear_text_input();
            }
        }
    }

    fn forward_unhandled_key(&self, keystroke: &gpui::Keystroke) -> bool {
        if !self.alive.get() {
            return false;
        }
        self.input.forward_unhandled_key(keystroke, &self.host)
    }

    fn with_popup_anchor(&self, open: PopupAnchorCallback, cx: &mut App) {
        if !self.alive.get() || !self.snapshot.borrow().presented {
            return;
        }
        if let Some(handle) = self
            .surfaces
            .borrow()
            .as_ref()
            .and_then(|surfaces| surfaces.any_steady_window())
        {
            let alive = Rc::clone(&self.alive);
            let snap = Rc::clone(&self.snapshot);
            cx.defer(move |cx| {
                if alive.get() && snap.borrow().presented {
                    open(handle, cx);
                }
            });
            return;
        }

        if let Some((window, hwnd)) = {
            let anchor = self.popup_anchor.borrow();
            anchor.window.zip(anchor.hwnd)
        } {
            self.show_anchor_hwnd(hwnd);
            let alive = Rc::clone(&self.alive);
            let snap = Rc::clone(&self.snapshot);
            let handle: AnyWindowHandle = window.into();
            cx.defer(move |cx| {
                if alive.get() && snap.borrow().presented {
                    open(handle, cx);
                }
            });
            return;
        }

        let should_open = {
            let mut anchor = self.popup_anchor.borrow_mut();
            anchor.pending.push_back(open);
            if anchor.opening {
                false
            } else {
                anchor.opening = true;
                true
            }
        };
        if !should_open {
            return;
        }

        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(1.0), px(1.0)));
        let Ok(mut options) = hosted_options(self.frame, bounds) else {
            self.popup_anchor.borrow_mut().opening = false;
            return;
        };
        options.show = false;

        let anchor_state = Rc::clone(&self.popup_anchor);
        let input_state = Rc::clone(&self.input);
        let theme_owner = self.theme_owner.get();
        let open_window = cx.open_window(options, move |window, cx| {
            if let Some(owner) = theme_owner {
                window.set_context_entity(owner, cx);
            }
            if let Some(hwnd) = native_handle(window) {
                let mut state = anchor_state.borrow_mut();
                state.hwnd = Some(hwnd);
                match SurfaceRegistration::new(hwnd, &input_state, SurfaceKind::Chrome) {
                    Ok(registration) => state.registration = Some(registration),
                    Err(error) => logging::write(
                        Level::Error,
                        &format!("embed: 1x1 anchor registration failed: {error}"),
                    ),
                }
            }
            cx.new(|_| PopupAnchorView)
        });

        let anchor_state = Rc::clone(&self.popup_anchor);
        let snap = Rc::clone(&self.snapshot);
        let alive = Rc::clone(&self.alive);
        cx.spawn(async move |cx: &mut AsyncApp| {
            let result = open_window.await;
            cx.update(|cx| match result {
                Ok(window) => {
                    if !alive.get() {
                        let _closed = window.update(cx, |_, window, _| window.remove_window());
                        anchor_state.borrow_mut().pending.clear();
                        return;
                    }
                    let mut pending = {
                        let mut state = anchor_state.borrow_mut();
                        state.opening = false;
                        state.window = Some(window);
                        std::mem::take(&mut state.pending)
                    };
                    if !snap.borrow().presented {
                        return;
                    }
                    // Copy the handle out first: an `if let` scrutinee's `Ref`
                    // lives through the body, and `place_and_show_anchor`
                    // borrows the state mutably.
                    let hwnd = anchor_state.borrow().hwnd;
                    if let Some(hwnd) = hwnd {
                        let guard = snap.borrow();
                        place_and_show_anchor(hwnd, &guard, &anchor_state);
                    }
                    let handle: AnyWindowHandle = window.into();
                    while let Some(callback) = pending.pop_front() {
                        if !alive.get() || !snap.borrow().presented {
                            break;
                        }
                        callback(handle, cx);
                    }
                }
                Err(error) => {
                    let mut state = anchor_state.borrow_mut();
                    state.opening = false;
                    state.pending.clear();
                    logging::write(
                        Level::Error,
                        &format!("embed: opening 1x1 popup anchor window failed: {error:#}"),
                    );
                }
            });
        })
        .detach();
    }

    fn popup_visibility_changed(&self, window: &Window, open: bool) {
        self.on_popup_visibility_changed(window, open);
    }

    fn glance_prompt_visibility_changed(&self, window: &Window, open: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        let key = hwnd.0.addr();
        if !open {
            self.input.leave_glance_prompt(hwnd);
            let _registration = self.popups.borrow_mut().remove(&key);
            self.release_popup_anchor_if_idle();
        } else if self.alive.get() && !self.popups.borrow().contains_key(&key) {
            match SurfaceRegistration::new(hwnd, &self.input, SurfaceKind::GlancePrompt) {
                Ok(registration) => {
                    self.popups.borrow_mut().insert(key, registration);
                }
                Err(error) => log::warn!("multi-page: could not register Glance prompt: {error}"),
            }
        }
    }

    fn notice_visibility_changed(&self, window: &Window, open: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        let key = hwnd.0.addr();
        if !open {
            let _registration = self.popups.borrow_mut().remove(&key);
            self.release_popup_anchor_if_idle();
            self.input.queue_hover_refresh();
        } else if self.alive.get() && !self.popups.borrow().contains_key(&key) {
            match SurfaceRegistration::new(hwnd, &self.input, SurfaceKind::Notice) {
                Ok(registration) => {
                    self.popups.borrow_mut().insert(key, registration);
                }
                Err(error) => log::warn!("quick window: could not register a card: {error}"),
            }
        }
    }

    fn focus_glance_prompt(&self, window: &Window, _cx: &mut App) -> bool {
        native_handle(window).is_some_and(|hwnd| self.input.focus_glance_prompt(hwnd))
    }

    fn trace_boost_popup(&self, window: &Window, serial: Option<u32>) {
        if let Some(hwnd) = native_handle(window) {
            crate::native_input::trace_boost_popup(hwnd, serial);
        }
    }

    fn set_flyout_light_dismiss(
        &self,
        window: &Window,
        target: Option<kr_shell::FlyoutLightDismiss>,
    ) {
        if let Some(hwnd) = native_handle(window) {
            crate::native_input::set_flyout_light_dismiss(hwnd, target);
        }
    }

    fn configure_passive_popup(&self, window: &Window) {
        self.configure_notification_popup(window, false);
    }

    fn configure_notification_popup(&self, window: &Window, interactive: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        // Passive display-only popups (`tab_preview`, `notification`) never take
        // focus and pass every pointer event straight through to the page/chrome
        // below (`fast/popup_host/panel.rs:6`, `tab_preview_surface.cpp:31-33`).
        // SAFETY: Reads extended window styles on a popup owned by this UI thread.
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        let (Ok(ex_flags), Ok(transparent)) = (
            isize::try_from(WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0),
            isize::try_from(WS_EX_TRANSPARENT.0),
        ) else {
            return;
        };
        let next = if interactive {
            (ex | ex_flags) & !transparent
        } else {
            ex | ex_flags | transparent
        };
        // SAFETY: Updates extended window styles on a popup owned by this UI thread.
        let _prev = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) };
        // A layered DirectComposition window draws nothing until given an alpha
        // (`fast/popup_host/panel.rs:116-117`).
        // SAFETY: Configures full opacity on the layered popup owned by this UI thread.
        let _alpha = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) };
        // SAFETY: Applies the updated frame styles without moving, resizing, or activating.
        let _applied = unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        };
    }

    fn configure_tool_window(
        &self,
        kind: ToolWindowKind,
        window: &Window,
        width_dip: f32,
        height_dip: f32,
        min_width_dip: f32,
        min_height_dip: f32,
    ) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        if self.tool_windows.borrow().contains_key(&kind) {
            return;
        }
        let (dark, high_contrast) = {
            let snap = self.snapshot.borrow();
            (snap.theme_dark, snap.theme_high_contrast)
        };
        let config = ToolWindowConfig {
            width_dip,
            height_dip,
            min_width_dip,
            min_height_dip,
            dark,
            high_contrast,
        };
        let shell_id = self.id;
        let input = Rc::clone(&self.input);
        let on_close = Box::new(move || {
            input.queue_hover_refresh();
            crate::spike::dismiss_tool_window_from_host(shell_id, kind);
        });
        match ToolWindowHandle::attach(hwnd, self.frame, &self.input, config, on_close) {
            Ok(handle) => {
                if kind == ToolWindowKind::Settings {
                    crate::settings_window::apply_settings_styles(hwnd);
                    crate::settings_window::center_settings_on_owner(hwnd, self.frame);
                }
                self.tool_windows.borrow_mut().insert(kind, handle);
            }
            Err(error) => {
                logging::write(
                    Level::Error,
                    &format!("embed: attaching {kind:?} tool window failed: {error}"),
                );
            }
        }
    }

    fn deactivated_by_outside_press(&self, window: &Window) -> bool {
        native_handle(window).is_some_and(crate::settings_window::outside_press)
    }

    fn tool_window_visibility_changed(&self, kind: ToolWindowKind, window: &Window, visible: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        let handles = self.tool_windows.borrow();
        if let Some(handle) = handles.get(&kind)
            && handle.hwnd() == hwnd
        {
            if visible {
                let (dark, high_contrast) = {
                    let snap = self.snapshot.borrow();
                    (snap.theme_dark, snap.theme_high_contrast)
                };
                if kind == ToolWindowKind::Settings {
                    crate::settings_window::center_settings_on_owner(hwnd, self.frame);
                }
                handle.set_titlebar_theme(dark, high_contrast);
                handle.show_and_activate();
            } else {
                if kind == ToolWindowKind::Settings {
                    crate::settings_window::hand_back_before_hide(hwnd, self.frame);
                }
                handle.hide();
            }
        }
    }
}

fn native_handle(window: &Window) -> Option<HWND> {
    let raw = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut c_void))
}

//! Host implementation of `kr_shell::ShellHost` for embedded browser frames.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Context, IntoElement, Render, Window, WindowHandle,
    div, point, px, size,
};
use kr_core::{core::geometry::Rect, layout::window_buttons::WindowButtonTargets};
use kr_shell::{ChromeSurface, PopupAnchorCallback, ShellHost, TextInputSurface, ToolWindowKind};
use log::Level;

use crate::{
    browser_abi::BrowserCallbacks,
    input::{InputState, SurfaceKind},
    logging,
    platform::{
        self, NativeWindow,
        hosted_window::hosted_options,
        input::SurfaceRegistration,
        native_handle,
        tool_window::{ToolWindowConfig, ToolWindowHandle, apply_tool_titlebar_theme},
    },
    snapshot::ShellSnapshot,
    surfaces::SteadySurfaces,
};

struct PopupAnchorView;

impl Render for PopupAnchorView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

#[derive(Default)]
struct PopupAnchorState {
    hwnd: Option<NativeWindow>,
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
    frame: NativeWindow,
    theme_owner: Cell<Option<gpui::EntityId>>,
    host: Rc<BrowserCallbacks>,
    input: Rc<InputState>,
    snapshot: Rc<RefCell<ShellSnapshot>>,
    surfaces: RefCell<Option<Rc<SteadySurfaces>>>,
    popups: RefCell<HashMap<platform::WindowKey, SurfaceRegistration>>,
    tool_windows: RefCell<HashMap<ToolWindowKind, ToolWindowHandle>>,
    active_popup: Cell<Option<NativeWindow>>,
    page_share: RefCell<Option<platform::PageShare>>,
    alive: Rc<Cell<bool>>,
    popup_anchor: Rc<RefCell<PopupAnchorState>>,
}

impl EmbedHost {
    pub(super) fn new(
        id: crate::registry::ShellId,
        frame: NativeWindow,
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
        if self.input.needs_popup_anchor() || has_open_menu {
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
            platform::hide_window(hwnd);
            self.popup_anchor.borrow_mut().visible = false;
        }
    }

    pub(super) fn release_popup_anchor_if_idle(&self) {
        if self.input.needs_popup_anchor() || self.snapshot.borrow().menu_id.is_some() {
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
            platform::hide_window(hwnd);
            self.popup_anchor.borrow_mut().visible = false;
        }
    }

    fn on_popup_visibility_changed(&self, window: &Window, open: bool, rests: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        if open {
            if !self.alive.get() {
                return;
            }
            let key = platform::window_key(hwnd);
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
            // An editor that asks for the keyboard means the popup it's in, and
            // not one that rests beside it.
            if !rests {
                self.active_popup.set(Some(hwnd));
            }
            self.input.open_popup(hwnd, rests);
        } else {
            if self.active_popup.get() == Some(hwnd) {
                self.active_popup.set(None);
            }
            self.input.set_popup_visible(hwnd, false);
            self.release_popup_anchor_if_idle();
        }
    }

    pub(super) fn on_popup_destroyed(&self, hwnd: NativeWindow) {
        if self.active_popup.get() == Some(hwnd) {
            self.active_popup.set(None);
        }
        let _removed = self.popups.borrow_mut().remove(&platform::window_key(hwnd));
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

    fn show_anchor_hwnd(&self, hwnd: NativeWindow) {
        let snap = self.snapshot.borrow();
        place_and_show_anchor(hwnd, &snap, &self.popup_anchor);
    }
}

fn place_and_show_anchor(
    hwnd: NativeWindow,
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
    if let Err(error) = platform::place_popup_anchor(hwnd, left, top) {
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
    fn plugin_directory(&self) -> Option<std::path::PathBuf> {
        self.host.plugins_folder()
    }

    fn open_plugin_folder(&self, _folder: &std::path::Path, cx: &mut App) {
        self.host.open_plugins_folder(cx);
    }

    fn interaction_generation(&self) -> Option<u64> {
        Some(self.input.interaction())
    }

    fn sync_theme_backdrops(&self, owner: gpui::EntityId, cx: &mut App) {
        let theme = kr_ui::theme_for_window(Some(owner), cx);
        let dark = theme.appearance == kr_ui::Appearance::Dark;
        let high_contrast = theme.system.high_contrast;
        let updates = {
            let handles = self.tool_windows.borrow();
            [ToolWindowKind::Settings, ToolWindowKind::TaskManager].map(|kind| {
                handles
                    .get(&kind)?
                    .prepare_titlebar_theme(dark, high_contrast)
            })
        };
        for (hwnd, dark) in updates.into_iter().flatten() {
            apply_tool_titlebar_theme(hwnd, dark);
        }
        platform::sync_window_backdrops(owner, cx);
    }

    fn new_clipboard_link(&self) -> Option<String> {
        platform::new_clipboard_link()
    }

    #[cfg(target_os = "linux")]
    fn find_clipboard_link(&self) -> Option<kr_ui::clipboard::ClipboardText> {
        self.alive.get().then(platform::find_clipboard_link)?
    }

    fn can_share_page(&self) -> bool {
        self.alive.get() && platform::PageShare::is_supported()
    }

    fn share_page(&self, url: &str, title: &str) {
        let previous = self.page_share.take();
        drop(previous);
        if self.alive.get() {
            match platform::PageShare::show(self.frame, url, title) {
                Ok(share) if self.alive.get() => *self.page_share.borrow_mut() = Some(share),
                Ok(_) => {}
                Err(error) => log::warn!("notification: {} failed: {error}", platform::SHARE_NAME),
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
            platform::popup_parent_origin(window, hwnd, frame)
        })
        .ok()?
    }

    #[cfg(windows)]
    fn browser_layer_owner(&self, window: &Window) -> Option<usize> {
        native_handle(window).map(|hwnd| hwnd.0 as usize)
    }

    fn download_file_drag(&self, window: &Window) -> Option<gpui::ExternalFileDrag> {
        let source = native_handle(window)?;
        self.alive
            .get()
            .then(|| platform::input::download_file_drag(&self.input, source))
            .flatten()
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
            platform::window_move::start(self.frame);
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
        self.input.set_chat_typing(matches!(
            surface,
            Some(TextInputSurface::Chrome(ChromeSurface::Chat(_)))
        ));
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
                // popup NativeWindow so Win32 focus is verified/completed after `ShowWindow(SW_SHOW)`.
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
        self.on_popup_visibility_changed(window, open, false);
    }

    fn resting_popup_opened(&self, window: &Window, focus: bool) {
        self.on_popup_visibility_changed(window, true, true);
        // Elsewhere the system gives a popup the keyboard as it shows it.
        if focus && cfg!(target_os = "linux") {
            self.focus_resting_popup(window);
        }
    }

    #[cfg(target_os = "linux")]
    fn focus_resting_popup(&self, window: &Window) {
        if let Some(window) = native_handle(window) {
            self.input.focus_resting_popup(window);
        }
    }

    fn glance_prompt_visibility_changed(&self, window: &Window, open: bool) {
        let Some(hwnd) = native_handle(window) else {
            return;
        };
        let key = platform::window_key(hwnd);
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
        let key = platform::window_key(hwnd);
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
            platform::input::trace_boost_popup(hwnd, serial);
        }
    }

    fn set_flyout_light_dismiss(
        &self,
        window: &Window,
        target: Option<kr_shell::FlyoutLightDismiss>,
    ) {
        if let Some(hwnd) = native_handle(window) {
            platform::input::set_flyout_light_dismiss(hwnd, target);
        }
    }

    fn configure_passive_popup(&self, window: &Window) {
        self.configure_notification_popup(window, false);
    }

    fn configure_notification_popup(&self, window: &Window, interactive: bool) {
        #[cfg(target_os = "linux")]
        platform::configure_notification_popup(window, interactive);
        #[cfg(not(target_os = "linux"))]
        if let Some(hwnd) = native_handle(window) {
            platform::configure_notification_popup(hwnd, interactive);
        }
    }

    #[cfg(target_os = "linux")]
    fn tool_window_parent(&self) -> Option<std::num::NonZeroIsize> {
        platform::tool_window_parent(self.frame)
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
        if !self.hides_tool_windows() {
            // The window closes instead, and draws its own frame.
            return;
        }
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
            crate::shell::input_actions::dismiss_tool_window_from_host(shell_id, kind);
        });
        match ToolWindowHandle::attach(hwnd, self.frame, &self.input, config, on_close) {
            Ok(handle) => {
                if kind == ToolWindowKind::Settings {
                    platform::settings_window::apply_settings_styles(hwnd);
                    platform::settings_window::center_settings_on_owner(hwnd, self.frame);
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

    fn tool_window_closing(&self, kind: ToolWindowKind) {
        let _closed = self.tool_windows.borrow_mut().remove(&kind);
    }

    fn deactivated_by_outside_press(&self, window: &Window) -> bool {
        native_handle(window).is_some_and(platform::settings_window::outside_press)
    }

    fn hides_tool_windows(&self) -> bool {
        cfg!(target_os = "windows")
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
                    platform::settings_window::center_settings_on_owner(hwnd, self.frame);
                }
                handle.set_titlebar_theme(dark, high_contrast);
                handle.show_and_activate();
            } else {
                if kind == ToolWindowKind::Settings {
                    platform::settings_window::hand_back_before_hide(hwnd, self.frame);
                }
                handle.hide();
            }
        }
    }
}

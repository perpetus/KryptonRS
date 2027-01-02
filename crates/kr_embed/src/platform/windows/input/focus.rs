//! Windows focus, pointer ownership, capture, and editor handoff.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use super::hooks::ResetBool;
use super::{ROUTER, route};
use crate::input::{HostFocus, InputState, PendingMenuDismiss, PendingPopupFocus, SurfaceKind};
use kr_core::model::focus_ownership::FocusOwner;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetActiveWindow, GetCapture, GetFocus, GetKeyState, IsWindowEnabled, SetActiveWindow,
            SetFocus, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
        },
        WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, IsChild, IsWindowVisible, PostMessageW,
            WindowFromPoint,
        },
    },
};

impl InputState {
    pub(crate) fn owns_window(&self, hwnd: HWND) -> bool {
        route(hwnd).is_some_and(|route| route.owner.id == self.id)
    }

    pub(crate) fn pointer_down(&self) -> bool {
        self.pointer_down.get()
            && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .into_iter()
                // SAFETY: Read-only query of mouse button state on this thread.
                .any(|key| unsafe { GetKeyState(i32::from(key.0)) } < 0)
    }

    pub(crate) fn can_handle_deferred_menu_input(&self) -> bool {
        // SAFETY: Read-only foreground query on this UI thread.
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: Read-only capture query on this UI thread.
        let captured = unsafe { GetCapture() };
        self.presented.get()
            && route(foreground).is_some_and(|route| route.owner.id == self.id)
            && !self.composing.get()
            && !self.size_move.get()
            && !self.menu_loop.get()
            && !self.pointer_down.get()
            && captured.is_invalid()
            && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .into_iter()
                .any(|key| {
                    // SAFETY: Each key is a Win32 mouse-button virtual key.
                    (unsafe { GetKeyState(i32::from(key.0)) }) < 0
                })
    }

    pub(crate) fn queue_menu_dismiss(&self, pending: PendingMenuDismiss) {
        if !self.presented.get() {
            return;
        }
        // Outside press takes precedence over scroll dismissal for the same tick.
        let existing = self.pending_menu_dismiss.get();
        if existing.is_some_and(|prev| prev.scroll.is_none() && pending.scroll.is_some()) {
            return;
        }
        self.pending_menu_dismiss.set(Some(pending));
        if self.menu_dismiss_queued.get() {
            return;
        }
        let Some(message) = ROUTER.with_borrow(|router| {
            router
                .hooks
                .as_ref()
                .map(|hooks| hooks.menu_dismiss_message)
        }) else {
            return;
        };
        self.menu_dismiss_queued.set(true);
        // SAFETY: The frame is registered and the queued payload carries an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.menu_dismiss_queued.set(false);
        }
    }

    pub(crate) fn set_focus_returning(&self, target: HWND) {
        if self.download_drag.borrow().is_some() {
            return;
        }
        self.returning_focus.set(true);
        let _reset = ResetBool(&self.returning_focus);
        // SAFETY: The target HWND is visible, enabled, and owned on this UI thread.
        let _previous = unsafe { SetFocus(Some(target)) };
    }

    /// Enters text-editor ownership, saving any active host target first and
    /// programmatically focusing `target_hwnd` for chrome editors.
    pub(crate) fn enter_text_focus(&self, target_hwnd: Option<HWND>) {
        self.chrome_text_hwnd.set(target_hwnd);
        if !self.begin_text_focus() {
            return;
        }
        if let Some(hwnd) = target_hwnd
            && !hwnd.is_invalid()
        {
            // SAFETY: Programmatic editor focus targets an owned child surface on this UI thread.
            let _previous = unsafe { SetFocus(Some(hwnd)) };
            // Coming from a popup this activates the window first, and the
            // browser gives the keyboard to the page on the way.
            // SAFETY: Read-only focus query on this UI thread.
            if !self.text_input_active.get() && unsafe { GetFocus() } == hwnd {
                let _begun = self.begin_text_focus();
            }
        }
    }

    /// Claims text focus for a popup editor whose `ShowWindow(SW_SHOW)` may
    /// still be queued asynchronously, and completes Win32 focus once shown.
    pub(crate) fn enter_popup_text_focus(&self, popup_hwnd: Option<HWND>) {
        self.chrome_text_hwnd.set(None);
        if !self.begin_text_focus() {
            return;
        }
        let Some(hwnd) = popup_hwnd.filter(|hwnd| {
            !hwnd.is_invalid()
                && route(*hwnd).is_some_and(|route| {
                    route.owner.id == self.id && route.surface == Some(SurfaceKind::GrabbingPopup)
                })
        }) else {
            return;
        };
        // SAFETY: Visibility and enabled checks accept a live UI-thread HWND.
        if unsafe { IsWindowVisible(hwnd) }.as_bool()
            // SAFETY: As above.
            && unsafe { IsWindowEnabled(hwnd) }.as_bool()
        {
            self.ensure_popup_win32_focus(hwnd);
        } else {
            let surface_generation = self.focus.borrow().surface_generation();
            self.pending_popup_focus.set(Some(PendingPopupFocus {
                hwnd,
                surface_generation,
            }));
        }
    }

    pub(crate) fn queue_popup_focus(&self, hwnd: HWND) {
        if !self.presented.get()
            || !self
                .pending_popup_focus
                .get()
                .is_some_and(|pending| pending.hwnd == hwnd)
            || self.popup_focus_queued.get()
        {
            return;
        }
        let Some(message) = ROUTER
            .with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.popup_focus_message))
        else {
            return;
        };
        self.popup_focus_queued.set(true);
        // SAFETY: The frame is registered and `WPARAM` carries an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.popup_focus_queued.set(false);
        }
    }

    pub(crate) fn finish_popup_text_focus(&self) {
        let Some(pending) = self.pending_popup_focus.take() else {
            return;
        };
        let still_valid = {
            let focus = self.focus.borrow();
            pending.surface_generation == focus.surface_generation()
                && self.text_input_active.get()
                && self.has_grabbing_popup()
                && matches!(focus.owner(), FocusOwner::Text | FocusOwner::Transient)
        };
        if !still_valid {
            return;
        }
        if !route(pending.hwnd).is_some_and(|route| {
            route.owner.id == self.id && route.surface == Some(SurfaceKind::GrabbingPopup)
        }) {
            return;
        }
        self.ensure_popup_win32_focus(pending.hwnd);
    }

    pub(crate) fn ensure_popup_win32_focus(&self, hwnd: HWND) {
        if !self.presented.get()
            || !self.active.get()
            || !self.text_input_active.get()
            || self.composing.get()
            || self.size_move.get()
            || self.menu_loop.get()
        {
            return;
        }
        // SAFETY: Read-only Win32 window state queries on this UI thread.
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        // SAFETY: As above.
        let enabled = unsafe { IsWindowEnabled(hwnd) }.as_bool();
        if !visible || !enabled {
            return;
        }
        // SAFETY: Read-only foreground query on this UI thread.
        let foreground = unsafe { GetForegroundWindow() };
        if !route(foreground).is_some_and(|route| route.owner.id == self.id) {
            return;
        }
        // SAFETY: Read-only focus and active-window queries on this UI thread.
        let current_focus = unsafe { GetFocus() };
        // SAFETY: As above.
        let current_active = unsafe { GetActiveWindow() };
        if current_focus == hwnd && current_active == hwnd {
            return;
        }
        if current_active != hwnd {
            // SAFETY: `hwnd` is a visible, enabled grabbing popup belonging to this foreground frame.
            let _prev_active = unsafe { SetActiveWindow(hwnd) };
        }
        // SAFETY: Verify Win32 focus after activation before focusing the popup.
        if unsafe { GetFocus() } != hwnd {
            // SAFETY: `hwnd` is a visible, enabled grabbing popup on this UI thread.
            let _prev_focus = unsafe { SetFocus(Some(hwnd)) };
        }
    }

    /// Moves keyboard focus into chrome on purpose for host-driven navigation
    /// (`ShellView::FocusNative`, `shell_view.cpp:1663-1690`).
    pub(crate) fn enter_keyboard_chrome(&self, target_hwnd: Option<HWND>) {
        self.sync_focus_surfaces();
        self.page_target.set(None);
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        self.note_keyboard_in_chrome();
        if let Some(hwnd) = target_hwnd
            && !hwnd.is_invalid()
            // SAFETY: Visibility and enabled state are read-only checks on this UI thread.
            && unsafe { IsWindowVisible(hwnd) }.as_bool()
            // SAFETY: As above.
            && unsafe { IsWindowEnabled(hwnd) }.as_bool()
        {
            // SAFETY: Host-requested native focus targets a visible, enabled chrome surface.
            let _previous = unsafe { SetFocus(Some(hwnd)) };
        }
    }

    pub(crate) fn host_focus(&self, target: HWND) -> Option<HWND> {
        if target.is_invalid() {
            return None;
        }
        let in_frame = target == self.frame
            // SAFETY: `frame` and `target` are HWND values checked on this UI thread.
            || unsafe { IsChild(self.frame, target) }.as_bool();
        if !in_frame {
            return None;
        }
        route(target)
            .is_some_and(|route| route.owner.id == self.id && route.surface.is_none())
            .then_some(target)
    }

    pub(crate) fn valid_host_target(&self, target: HWND) -> bool {
        if self.host_focus(target).is_none() {
            return false;
        }
        // SAFETY: Visibility query accepts an owned HWND value directly.
        let visible = unsafe { IsWindowVisible(target) }.as_bool();
        // SAFETY: Enabled query accepts an owned HWND value directly.
        visible && unsafe { IsWindowEnabled(target) }.as_bool()
    }

    pub(crate) fn resolve_restore_target(&self) -> Option<HWND> {
        let saved = self.page_target.get()?;
        if self.valid_host_target(saved) {
            return Some(saved);
        }
        if self.valid_host_target(self.frame) {
            self.page_target.set(Some(self.frame));
            return Some(self.frame);
        }
        None
    }

    /// Completes the native hand-back after the shared generations are checked.
    pub(crate) fn restore_focus(&self, target: HWND) {
        self.returning_focus.set(true);
        let _reset = ResetBool(&self.returning_focus);
        if let Some(HostFocus { context, callback }) = self.host_focus {
            crate::reentrancy::host_call_without_app(|| {
                // SAFETY: This posted frame message is scoped to the live, presented instance.
                // No registry or GPUI state is borrowed while the browser restores page focus.
                unsafe { callback(context) };
            });
        } else {
            // SAFETY: The spike target is a visible, enabled page descendant on the UI thread.
            let _previous = unsafe { SetFocus(Some(target)) };
        }
    }

    pub(crate) fn try_return_focus_keyboard(&self) {
        self.sync_focus_surfaces();
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore_with_mode(target, true) {
            return;
        }
        self.set_focus_returning(target);
    }

    pub(crate) fn can_restore(&self, target: HWND) -> bool {
        self.can_restore_with_mode(target, false)
    }

    pub(crate) fn can_restore_with_mode(&self, target: HWND, keyboard: bool) -> bool {
        if !self.presented.get()
            || self.size_move.get()
            || self.menu_loop.get()
            || self.composing.get()
            || self.pointer_down.get()
        {
            return false;
        }
        let focus = self.focus.borrow();
        if !self.ownership_allows_return(&focus, focus.generation()) {
            return false;
        }
        let owner = focus.owner();
        drop(focus);
        // SAFETY: These queries read the current foreground and UI-thread focus.
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: The focus can be null and route() handles it.
        let current = unsafe { GetFocus() };
        if current == target
            || !route(foreground).is_some_and(|route| route.owner.id == self.id)
            || !route(current)
                .is_some_and(|route| route.owner.id == self.id && route.surface.is_some())
        {
            return false;
        }
        if !self.valid_host_target(target) {
            return false;
        }
        // SAFETY: The no-capture and physical button checks read this UI thread's input state.
        let captured = unsafe { GetCapture() };
        if !captured.is_invalid()
            || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .iter()
                .any(|key| {
                    // SAFETY: Each virtual key is a fixed Win32 mouse-button code.
                    let state = unsafe { GetKeyState(i32::from(key.0)) };
                    state < 0
                })
        {
            return false;
        }
        // Only an active `PointerChrome` loan defers focus return while the cursor stays
        // over chrome (`shell_view.cpp:2826`). Leaving text or keyboard returns proceed at once.
        if keyboard || owner != FocusOwner::PointerChrome {
            return true;
        }
        let mut cursor = POINT::default();
        // SAFETY: The cursor position slot is writable.
        if unsafe { GetCursorPos(&raw mut cursor) }.is_err() {
            return false;
        }
        // SAFETY: GetCursorPos produced a screen-space point.
        let hover = unsafe { WindowFromPoint(cursor) };
        // Hidden-surface escape (`shell_view.cpp:2826-2833`): if `current` is an
        // already-hidden chrome child, return focus even when the cursor sits on chrome.
        // SAFETY: Visibility check accepts an owned HWND value directly.
        let current_visible = unsafe { IsWindowVisible(current) }.as_bool();
        !(current_visible
            && route(hover)
                .is_some_and(|route| route.owner.id == self.id && route.surface.is_some()))
    }
}

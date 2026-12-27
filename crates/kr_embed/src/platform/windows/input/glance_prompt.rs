//! Keyboard ownership for the otherwise non-activating Glance card.

use super::{
    FocusOwner, GetCapture, GetFocus, GetForegroundWindow, GetKeyState, HWND, InputState,
    IsWindowVisible, MSG, ROUTER, Route, SetActiveWindow, SetFocus, SurfaceKind, VK_CONTROL,
    VK_ESCAPE, VK_F6, VK_LBUTTON, VK_MENU, VK_RBUTTON, WM_KEYDOWN, route,
};
use crate::shell::input_actions;

impl InputState {
    pub(crate) fn focus_glance_prompt(&self, hwnd: HWND) -> bool {
        // SAFETY: The popup HWND belongs to this UI thread and visibility is read-only.
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || self.pointer_down.get() {
            return false;
        }
        // SAFETY: Reads the focus HWND on the attached UI thread.
        let current = unsafe { GetFocus() };
        let Some(target) = self.host_focus(current) else {
            return false;
        };
        if [VK_LBUTTON, VK_RBUTTON].into_iter().any(|button| {
            // SAFETY: The keys are fixed mouse virtual-key codes.
            unsafe { GetKeyState(i32::from(button.0)) < 0 }
        }) {
            return false;
        }
        self.page_target.set(Some(target));
        self.pending.set(None);
        self.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        // SAFETY: Explicit F6 activation of the live owned popup on this UI thread.
        let _active = unsafe { SetActiveWindow(hwnd) };
        // SAFETY: The focus target is the popup just activated on this UI thread.
        let _previous = unsafe { SetFocus(Some(hwnd)) };
        // SAFETY: Read-only query on the same thread confirms activation.
        let focused = unsafe { GetFocus() } == hwnd;
        if !focused {
            self.focus.borrow_mut().enter(FocusOwner::Page);
        }
        focused
    }

    pub(crate) fn leave_glance_prompt(&self, hwnd: HWND) -> bool {
        // SAFETY: Read-only native focus query on the shared UI thread.
        if unsafe { GetFocus() } != hwnd
            || self.focus.borrow().owner() != FocusOwner::KeyboardChrome
        {
            return false;
        }
        // SAFETY: Read-only foreground query before intentionally reactivating the owner.
        let foreground = unsafe { GetForegroundWindow() };
        if !route(foreground).is_some_and(|route| route.owner.id == self.id) {
            return false;
        }
        self.focus.borrow_mut().enter(FocusOwner::Page);
        // This runs before SW_HIDE, while the outgoing HWND still owns focus.
        self.try_return_focus_keyboard();
        true
    }
}

pub(super) fn try_handle_key(message: &MSG) -> bool {
    if message.message != WM_KEYDOWN {
        return false;
    }
    let dismiss = message.wParam.0 == usize::from(VK_ESCAPE.0);
    if !dismiss && message.wParam.0 != usize::from(VK_F6.0) {
        return false;
    }
    let Some(Route { owner, surface }) = route(message.hwnd) else {
        return false;
    };
    if owner.composing.get() || owner.menu_loop.get() || owner.size_move.get() {
        return false;
    }
    // SAFETY: These fixed virtual-key and capture queries only read UI-thread input.
    let ctrl = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
    // SAFETY: The virtual key is the fixed Alt key code.
    let alt = unsafe { GetKeyState(i32::from(VK_MENU.0)) } < 0;
    // SAFETY: Read-only native capture query on this UI thread.
    let captured = !unsafe { GetCapture() }.is_invalid();
    if ctrl || alt || captured {
        return false;
    }
    owner.sync_focus_surfaces();
    if owner.focus.borrow().owner() == FocusOwner::Transient || !visible(&owner) {
        return false;
    }
    if !dismiss && surface == Some(SurfaceKind::GlancePrompt) {
        return owner.leave_glance_prompt(message.hwnd);
    }
    input_actions::try_glance_prompt_key(owner.id, dismiss)
}

fn visible(owner: &InputState) -> bool {
    ROUTER.with_borrow(|router| {
        router.surfaces.iter().any(|(key, surface)| {
            if surface.kind != SurfaceKind::GlancePrompt
                || !surface
                    .owner
                    .upgrade()
                    .is_some_and(|state| state.id == owner.id)
            {
                return false;
            }
            let hwnd = HWND(std::ptr::without_provenance_mut(*key));
            // SAFETY: The registered native popup belongs to the attached UI thread.
            unsafe { IsWindowVisible(hwnd) }.as_bool()
        })
    })
}

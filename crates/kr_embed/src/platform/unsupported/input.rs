//! Input registration is unavailable until the backend can deliver host native events.

use std::{io, rc::Rc};

use super::{NativeWindow, unavailable};
use crate::{
    browser_abi::BrowserCallbacks,
    input::{HostFocus, InputState, SurfaceKind},
    registry::ShellId,
};

pub(crate) type NativePoint = super::NativePoint;
pub(crate) type NativeKeyEvent = ();

/// Associates an input state with an attached frame.
pub(crate) struct InputRegistration(Rc<InputState>);

impl InputRegistration {
    /// Native hook and frame registration are unavailable.
    pub(crate) fn new(
        _id: ShellId,
        _frame: NativeWindow,
        _host: Option<HostFocus>,
    ) -> gpui::Result<Self> {
        Err(unavailable().into())
    }

    pub(crate) fn state(&self) -> &Rc<InputState> {
        &self.0
    }

    /// No frame registration can select a presented profile.
    pub(crate) fn present(&self, _presented: bool) -> Option<ShellId> {
        None
    }
}

/// Token requiring native surface registration before it can be created.
pub(crate) struct SurfaceRegistration;

impl SurfaceRegistration {
    /// No native surface can be registered.
    pub(crate) fn new(
        _window: NativeWindow,
        _owner: &Rc<InputState>,
        _kind: SurfaceKind,
    ) -> io::Result<Self> {
        Err(unavailable())
    }
}

/// No download drag source can be installed without native input.
pub(crate) fn download_file_drag(
    _state: &Rc<InputState>,
    _source: NativeWindow,
) -> Option<gpui::ExternalFileDrag> {
    None
}

impl InputState {
    /// Native drag ownership never starts.
    pub(crate) fn cancel_download_drag(&self) {}
    /// There is no native ownership route.
    pub(crate) fn owns_window(&self, _window: NativeWindow) -> bool {
        false
    }
    /// Native popup visibility is unavailable.
    pub(crate) fn has_visible_grabbing_popup(&self) -> bool {
        false
    }
    /// Native pointer state is unavailable.
    pub(crate) fn pointer_down(&self) -> bool {
        false
    }
    /// No native popup is registered.
    pub(crate) fn open_popup(&self, _window: NativeWindow, _rests: bool) {}
    /// No native popup is registered.
    pub(crate) fn set_popup_visible(&self, _window: NativeWindow, _visible: bool) {}
    /// Native editor focus is unavailable.
    pub(crate) fn enter_text_focus(&self, _window: Option<NativeWindow>) {}
    /// Native popup editor focus is unavailable.
    pub(crate) fn enter_popup_text_focus(&self, _window: Option<NativeWindow>) {}
    /// There is no native Glance prompt to focus.
    pub(crate) fn focus_glance_prompt(&self, _window: NativeWindow) -> bool {
        false
    }
    /// There is no native Glance prompt focus to relinquish.
    pub(crate) fn leave_glance_prompt(&self, _window: NativeWindow) -> bool {
        false
    }
    /// Native keyboard focus is unavailable.
    pub(crate) fn enter_keyboard_chrome(&self, _window: Option<NativeWindow>) {}
    /// There is no native key event to forward.
    pub(crate) fn forward_unhandled_key(
        &self,
        _key: &gpui::Keystroke,
        _host: &BrowserCallbacks,
    ) -> bool {
        false
    }
    /// No native page focus target exists.
    pub(crate) fn resolve_restore_target(&self) -> Option<NativeWindow> {
        None
    }
    /// No native eligibility check can succeed before input attachment.
    pub(crate) fn can_restore(&self, _target: NativeWindow) -> bool {
        false
    }
    /// No native focus transfer is available.
    pub(crate) fn restore_focus(&self, _target: NativeWindow) {}
    /// No native focus target can be associated with the host frame.
    pub(crate) fn host_focus(&self, _target: NativeWindow) -> Option<NativeWindow> {
        None
    }
}

/// Live native state needed to grant automatic focus is unavailable.
pub(crate) fn address_focus_allowed(_state: &InputState) -> bool {
    false
}
/// No native keyboard focus can belong to chrome.
pub(crate) fn keyboard_in_chrome(_id: ShellId) -> bool {
    false
}
/// There is no native frame queue for posted events.
pub(crate) struct FrameWake;

impl FrameWake {
    /// There is no native delivery target for hover refresh.
    pub(crate) fn hover(_frame: NativeWindow) -> Option<Self> {
        None
    }
    /// There is no native delivery target for focus hand-back.
    pub(crate) fn focus_return(_frame: NativeWindow) -> Option<Self> {
        None
    }
    /// No native frame work can be posted.
    pub(crate) fn post(self, _id: ShellId) -> bool {
        false
    }
}

/// No native drain wake is armed.
pub(crate) fn clear_drain_wake() {}
/// No native drain wake can be posted.
pub(crate) fn post_drain_wake(_owner: Option<ShellId>) {}
/// No native drain timer can be armed.
pub(crate) fn arm_drain_timer(_frame: NativeWindow) {}
/// There is no native popup to trace.
pub(crate) fn trace_boost_popup(_window: NativeWindow, _serial: Option<u32>) {}
/// No native press can dismiss a registered flyout.
pub(crate) fn set_flyout_light_dismiss(
    _window: NativeWindow,
    _target: Option<kr_shell::FlyoutLightDismiss>,
) {
}

/// No native focus query is available.
pub(crate) fn current_focus() -> NativeWindow {
    NativeWindow::default()
}

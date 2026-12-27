//! Logical ownership for chrome on a shared Wayland seat.

use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    mem::size_of,
    rc::{Rc, Weak},
};

use crate::{
    browser_abi::BrowserCallbacks,
    input::{HostFocus, InputState, SurfaceKind},
    registry::ShellId,
};
use kr_abi_types::{
    KrLinuxKeyFlags_KR_LINUX_KEY_ALT as ALT, KrLinuxKeyFlags_KR_LINUX_KEY_ALT_GRAPH as ALT_GRAPH,
    KrLinuxKeyFlags_KR_LINUX_KEY_CONTROL as CONTROL, KrLinuxKeyFlags_KR_LINUX_KEY_REPEAT as REPEAT,
    KrLinuxKeyFlags_KR_LINUX_KEY_SHIFT as SHIFT, KrLinuxKeyFlags_KR_LINUX_KEY_SUPER as SUPER,
    KrLinuxKeyPress,
};

use super::{NativeWindow, runtime};

pub(crate) type NativePoint = super::unsupported::NativePoint;
pub(crate) type NativeKeyEvent = ();

thread_local! {
    static FRAMES: RefCell<HashMap<ShellId, Weak<InputState>>> = RefCell::new(HashMap::new());
    static SURFACES: RefCell<HashMap<NativeWindow, Surface>> = RefCell::new(HashMap::new());
}

struct Surface {
    owner: Weak<InputState>,
    kind: SurfaceKind,
    visible: bool,
}

pub(crate) struct InputRegistration(Rc<InputState>);

impl InputRegistration {
    pub(crate) fn new(
        id: ShellId,
        frame: NativeWindow,
        host: Option<HostFocus>,
    ) -> gpui::Result<Self> {
        let state = Rc::new(InputState::new(id, frame, Rc::new(()), host));
        FRAMES.with_borrow_mut(|frames| frames.insert(id, Rc::downgrade(&state)));
        Ok(Self(state))
    }

    pub(crate) fn state(&self) -> &Rc<InputState> {
        &self.0
    }

    pub(crate) fn present(&self, presented: bool) -> Option<ShellId> {
        self.0.presented.set(presented);
        let (true, Some(roles)) = (presented, runtime::roles(self.0.frame)) else {
            if !presented {
                runtime::keyboard(self.0.frame, None, false);
            }
            return None;
        };
        FRAMES.with_borrow(|frames| {
            frames
                .values()
                .filter_map(Weak::upgrade)
                .find_map(|previous| {
                    (previous.id != self.0.id
                        && previous.is_presented()
                        && runtime::roles(previous.frame)
                            .is_some_and(|parent| parent.key() == roles.key()))
                    .then(|| {
                        previous.presented.set(false);
                        previous.id
                    })
                })
        })
    }
}

impl Drop for InputRegistration {
    fn drop(&mut self) {
        FRAMES.with_borrow_mut(|frames| frames.remove(&self.0.id));
    }
}

pub(crate) struct SurfaceRegistration(NativeWindow);

impl SurfaceRegistration {
    pub(crate) fn new(
        window: NativeWindow,
        owner: &Rc<InputState>,
        kind: SurfaceKind,
    ) -> io::Result<Self> {
        SURFACES.with_borrow_mut(|surfaces| {
            surfaces.insert(
                window,
                Surface {
                    owner: Rc::downgrade(owner),
                    kind,
                    visible: false,
                },
            );
        });
        Ok(Self(window))
    }
}

impl Drop for SurfaceRegistration {
    fn drop(&mut self) {
        SURFACES.with_borrow_mut(|surfaces| surfaces.remove(&self.0));
    }
}

impl InputState {
    pub(crate) fn cancel_download_drag(&self) {}
    pub(crate) fn owns_window(&self, window: NativeWindow) -> bool {
        SURFACES.with_borrow(|surfaces| {
            surfaces
                .get(&window)
                .and_then(|surface| surface.owner.upgrade())
                .is_some_and(|owner| owner.id == self.id)
        })
    }
    pub(crate) fn has_visible_grabbing_popup(&self) -> bool {
        SURFACES.with_borrow(|surfaces| {
            surfaces.values().any(|surface| {
                surface.kind == SurfaceKind::GrabbingPopup
                    && surface.visible
                    && surface
                        .owner
                        .upgrade()
                        .is_some_and(|owner| owner.id == self.id)
            })
        })
    }
    pub(crate) fn pointer_down(&self) -> bool {
        self.pointer_down.get()
    }
    pub(crate) fn set_popup_visible(&self, window: NativeWindow, visible: bool) {
        SURFACES.with_borrow_mut(|surfaces| {
            if let Some(surface) = surfaces.get_mut(&window) {
                surface.visible = visible;
            }
        });
        self.popup_visibility_changed(window, visible);
        if visible {
            self.enter_keyboard_chrome(Some(window));
        } else if !self.has_visible_grabbing_popup() && !self.text_input_active.get() {
            runtime::keyboard(self.frame, None, false);
        }
    }
    pub(crate) fn enter_text_focus(&self, window: Option<NativeWindow>) {
        if let Some(NativeWindow::Wayland(surface)) = window {
            runtime::keyboard(self.frame, Some(surface), true);
        }
    }
    pub(crate) fn enter_popup_text_focus(&self, window: Option<NativeWindow>) {
        self.enter_text_focus(window);
    }
    pub(crate) fn focus_glance_prompt(&self, window: NativeWindow) -> bool {
        self.enter_text_focus(Some(window));
        true
    }
    pub(crate) fn leave_glance_prompt(&self, _window: NativeWindow) -> bool {
        runtime::keyboard(self.frame, None, false);
        true
    }
    pub(crate) fn enter_keyboard_chrome(&self, window: Option<NativeWindow>) {
        if let Some(NativeWindow::Wayland(surface)) = window {
            runtime::keyboard(self.frame, Some(surface), false);
        }
    }
    pub(crate) fn forward_unhandled_key(
        &self,
        _key: &gpui::Keystroke,
        host: &BrowserCallbacks,
    ) -> bool {
        let Some(press) = runtime::native_host().and_then(|wayland| wayland.current_key_press())
        else {
            return false;
        };
        if self.key_forwarded.replace(true) {
            return false;
        }
        let flags = [
            (press.modifiers.shift, SHIFT),
            (press.modifiers.control, CONTROL),
            (press.modifiers.alt, ALT),
            (press.modifiers.platform, SUPER),
            (press.alt_graph, ALT_GRAPH),
            (press.repeat, REPEAT),
        ]
        .into_iter()
        .filter_map(|(active, flag)| active.then_some(flag))
        .fold(0, |flags, flag| flags | flag);
        let event = KrLinuxKeyPress {
            struct_size: size_of::<KrLinuxKeyPress>(),
            evdev_code: press.evdev_code,
            flags: flags as u32,
            keysym: press.keysym,
        };
        let result = host.unhandled_key(std::ptr::from_ref(&event).cast());
        self.key_forwarded.set(false);
        result
    }
    pub(crate) fn resolve_restore_target(&self) -> Option<NativeWindow> {
        Some(self.frame)
    }
    pub(crate) fn can_restore(&self, _target: NativeWindow) -> bool {
        self.is_presented()
    }
    pub(crate) fn restore_focus(&self, _target: NativeWindow) {
        runtime::keyboard(self.frame, None, false);
    }
    pub(crate) fn host_focus(&self, target: NativeWindow) -> Option<NativeWindow> {
        Some(target)
    }
}

pub(crate) fn download_file_drag(
    _state: &Rc<InputState>,
    _source: NativeWindow,
) -> Option<gpui::ExternalFileDrag> {
    None
}
pub(crate) fn address_focus_allowed(state: &InputState) -> bool {
    state.is_presented() && runtime::roles(state.frame).is_some()
}
pub(crate) fn keyboard_in_chrome(_id: ShellId) -> bool {
    false
}
pub(crate) struct FrameWake;
impl FrameWake {
    pub(crate) fn hover(_frame: NativeWindow) -> Option<Self> {
        None
    }
    pub(crate) fn focus_return(_frame: NativeWindow) -> Option<Self> {
        None
    }
    pub(crate) fn post(self, _id: ShellId) -> bool {
        false
    }
}
pub(crate) fn clear_drain_wake() {}
pub(crate) fn post_drain_wake(_owner: Option<ShellId>) {
    runtime::later(crate::reentrancy::flush_in_app);
}
pub(crate) fn arm_drain_timer(_frame: NativeWindow) {}
pub(crate) fn trace_boost_popup(_window: NativeWindow, _serial: Option<u32>) {}
pub(crate) fn set_flyout_light_dismiss(
    _window: NativeWindow,
    _target: Option<kr_shell::FlyoutLightDismiss>,
) {
}
pub(crate) fn current_focus() -> NativeWindow {
    NativeWindow::default()
}

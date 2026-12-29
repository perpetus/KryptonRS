//! Windows surface subclass lifetime and popup visibility.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use super::frame::{beside_library, frame_hit};
use super::{ROUTER, Route, route};
use crate::{
    input::{InputState, SurfaceKind},
    platform::window_key,
};
use kr_core::layout::frame_hit_test::FrameHit;
use std::{io, ptr, rc::Rc};

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Controls::WM_MOUSELEAVE,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            HTTRANSPARENT, IsWindowVisible, WM_ACTIVATE, WM_ACTIVATEAPP, WM_CANCELMODE,
            WM_CAPTURECHANGED, WM_CLOSE, WM_KEYDOWN, WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSELEAVE,
            WM_SHOWWINDOW, WM_SYSKEYDOWN,
        },
    },
};

pub(crate) const SURFACE_SUBCLASS: usize = 2;

pub(crate) struct SurfaceRegistration {
    hwnd: HWND,
    identity: Rc<()>,
}

impl SurfaceRegistration {
    pub(crate) fn new(hwnd: HWND, owner: &Rc<InputState>, kind: SurfaceKind) -> io::Result<Self> {
        if ROUTER.with_borrow(|router| router.surfaces.contains_key(window_key(hwnd))) {
            return Err(io::Error::other("the chrome surface is already registered"));
        }
        // SAFETY: GPUI just created this surface on the calling UI thread.
        if !unsafe { SetWindowSubclass(hwnd, Some(surface_proc), SURFACE_SUBCLASS, 0) }.as_bool() {
            return Err(io::Error::other("could not subclass the chrome surface"));
        }
        // Retained `AnchoredPopup` windows (`patch 0010`) keep their registration
        // across hides; `visible` counts only open/shown grabbing popups.
        let initially_visible = kind == SurfaceKind::GrabbingPopup
            // SAFETY: Visibility query reads an owned UI-thread HWND directly.
            && unsafe { IsWindowVisible(hwnd) }.as_bool();
        let identity = Rc::new(());
        ROUTER.with_borrow_mut(|router| {
            router
                .surfaces
                .register(window_key(hwnd), owner, kind, initially_visible, &identity);
        });
        if initially_visible {
            owner.grabbing_popups.set(owner.grabbing_popups.get() + 1);
            owner.sync_focus_surfaces();
        }
        Ok(Self { hwnd, identity })
    }
}

impl Drop for SurfaceRegistration {
    fn drop(&mut self) {
        remove_surface(self.hwnd, Some(&self.identity));
    }
}

pub(crate) fn remove_surface(hwnd: HWND, identity: Option<&Rc<()>>) {
    let surface =
        ROUTER.with_borrow_mut(|router| router.surfaces.remove(window_key(hwnd), identity));
    let Some(surface) = surface else { return };
    // SAFETY: Only registered HWNDs have this subclass, all on the current thread.
    let _removed = unsafe { RemoveWindowSubclass(hwnd, Some(surface_proc), SURFACE_SUBCLASS) };
    if surface.kind == SurfaceKind::GrabbingPopup
        && surface.visible
        && let Some(owner) = surface.owner.upgrade()
    {
        let remaining = owner.grabbing_popups.get().saturating_sub(1);
        owner.grabbing_popups.set(remaining);
        owner.sync_focus_surfaces();
        if remaining == 0 {
            owner.queue_focus_return();
            owner.queue_hover_refresh();
        }
    }
}

pub(crate) fn trace_boost_popup(hwnd: HWND, serial: Option<u32>) {
    let tracked = ROUTER.with_borrow_mut(|router| {
        let Some(surface) = router.surfaces.get_mut(window_key(hwnd)) else {
            return false;
        };
        surface.boost_serial = serial;
        true
    });
    if let Some(serial) = serial {
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: serial {serial} native popup hwnd={:#x}, tracked={tracked}", hwnd.0.addr());
    }
}

pub(crate) fn trace_boost_surface_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) {
    if !matches!(
        message,
        WM_SHOWWINDOW | WM_ACTIVATE | WM_CLOSE | WM_NCDESTROY
    ) {
        return;
    }
    let serial = ROUTER.with_borrow(|router| router.surfaces.get(window_key(hwnd))?.boost_serial);
    let Some(serial) = serial else { return };
    let hwnd = hwnd.0.addr();
    match message {
        WM_SHOWWINDOW => {
            log::info!(target: "krypton_ui::popup_lifecycle",
                "boost: serial {serial} hwnd={hwnd:#x} native shown={}, reason={}", wparam.0 != 0, lparam.0);
        }
        WM_ACTIVATE => {
            log::info!(target: "krypton_ui::popup_lifecycle",
                "boost: serial {serial} hwnd={hwnd:#x} native active={}, peer={:#x}",
                wparam.0 & 0xffff != 0, lparam.0);
        }
        WM_CLOSE => {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} hwnd={hwnd:#x} native close");
        }
        WM_NCDESTROY => {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} hwnd={hwnd:#x} native destroy");
        }
        _ => {}
    }
}

fn popup_rests(hwnd: HWND) -> bool {
    ROUTER.with_borrow(|router| router.surfaces.rests(window_key(hwnd)))
}

pub(crate) unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    {
        trace_boost_surface_message(hwnd, message, wparam, lparam);
        if matches!(message, WM_ACTIVATE | WM_ACTIVATEAPP)
            && let Some(Route {
                owner,
                surface: Some(SurfaceKind::GrabbingPopup),
            }) = route(hwnd)
            && owner.owns_activation_target(hwnd)
        {
            owner.observe_window_activation(message, wparam, lparam);
            if message == WM_ACTIVATE && popup_rests(hwnd) {
                owner.set_popup_visible(hwnd, wparam.0 & 0xffff != 0);
            }
        }
    }
    match message {
        // Move and resize areas under a chrome surface belong to the frame
        // (`NativeFrame::IslandProcedure`, `native_frame.cpp:381-387`). A child
        // must never answer HTCAPTION itself, or Windows moves the child.
        WM_NCHITTEST => {
            if let Some(Route {
                owner,
                surface: Some(SurfaceKind::Chrome),
            }) = route(hwnd)
                && (frame_hit(&owner, lparam).is_some_and(|hit| hit != FrameHit::Client)
                    || beside_library(&owner, hwnd, lparam))
            {
                return LRESULT(isize::try_from(HTTRANSPARENT).unwrap_or(-1));
            }
        }
        WM_SHOWWINDOW if lparam.0 == 0 => {
            if let Some(Route {
                owner,
                surface: Some(SurfaceKind::GrabbingPopup),
            }) = route(hwnd)
            {
                let shown = wparam.0 != 0;
                if !shown || !popup_rests(hwnd) {
                    owner.set_popup_visible(hwnd, shown);
                }
                if shown {
                    owner.queue_popup_focus(hwnd);
                }
            }
        }
        WM_NCDESTROY => {
            let owner_id = route(hwnd).and_then(|route| {
                (route.surface == Some(SurfaceKind::GrabbingPopup)).then_some(route.owner.id)
            });
            remove_surface(hwnd, None);
            if let Some(id) = owner_id {
                crate::shell::chrome::on_popup_destroyed(id, hwnd);
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if let Some(Route { owner, .. }) = route(hwnd) {
                owner.pointer_down.set(false);
                owner.queue_focus_return();
                owner.queue_hover_refresh();
            }
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            if let Some(Route { owner, .. }) = route(hwnd) {
                owner.queue_hover_refresh();
            }
        }
        _ => {}
    }
    // SAFETY: All other behavior belongs to GPUI's window procedure.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && let Some(Route { owner, .. }) = route(hwnd)
    {
        crate::shell::flush_reentrant_tasks(owner.id);
    }
    result
}

impl InputState {
    pub(crate) fn has_visible_grabbing_popup(&self) -> bool {
        self.has_grabbing_popup()
            && ROUTER.with_borrow(|router| {
                router.surfaces.iter().any(|(hwnd, surface)| {
                    surface.kind == SurfaceKind::GrabbingPopup
                        && surface.visible
                        && surface.owner.upgrade().is_some_and(|owner| owner.id == self.id)
                        // SAFETY: Registered HWNDs remain on the current UI thread.
                        && unsafe { IsWindowVisible(HWND(ptr::without_provenance_mut(*hwnd))) }
                            .as_bool()
                })
            })
    }

    /// Counts an opening popup. One that `rests` counts from when its window
    /// takes the keyboard, and only until it loses it.
    pub(crate) fn open_popup(&self, hwnd: HWND, rests: bool) {
        ROUTER.with_borrow_mut(|router| router.surfaces.set_rests(window_key(hwnd), rests));
        super::popup_follow::popup_opened(self);
        if !rests {
            self.set_popup_visible(hwnd, true);
        }
    }

    pub(crate) fn set_popup_visible(&self, hwnd: HWND, visible: bool) {
        let transitioned = ROUTER
            .with_borrow_mut(|router| router.surfaces.set_popup_visible(window_key(hwnd), visible));
        if !transitioned {
            return;
        }
        self.popup_visibility_changed(hwnd, visible);
    }
}

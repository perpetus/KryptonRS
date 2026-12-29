//! Keeps open popups in their place while the browser window moves.
//!
//! A popup is a window of its own, placed on the screen, so the system leaves
//! it behind when its browser window moves.

#![expect(unsafe_code, reason = "Win32 window placement on the host UI thread")]

use std::rc::Rc;

use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowPos,
    },
};

use super::ROUTER;
use crate::input::{InputState, SurfaceKind};

fn client_origin(frame: HWND) -> Option<POINT> {
    // SAFETY: `frame` is a live window of this thread.
    if unsafe { IsIconic(frame) }.as_bool() {
        return None;
    }
    let mut origin = POINT::default();
    // SAFETY: `frame` is a live window of this thread, and `origin` is writable.
    unsafe { ClientToScreen(frame, &raw mut origin) }
        .as_bool()
        .then_some(origin)
}

/// Notes where the browser window is, once a popup opens over it.
pub(super) fn popup_opened(owner: &InputState) {
    let origin = client_origin(owner.frame);
    ROUTER.with_borrow_mut(|router| {
        if let Some(frame) = router.frames.get_mut(&owner.frame.into()) {
            frame.popups_from = origin;
        }
    });
}

/// Moves the popups along after the browser window has moved.
pub(super) fn frame_moved(owner: &Rc<InputState>) {
    let Some(origin) = client_origin(owner.frame) else {
        return;
    };
    let (from, popups) = ROUTER.with_borrow_mut(|router| {
        let from = router
            .frames
            .get_mut(&owner.frame.into())
            .and_then(|frame| frame.popups_from.as_mut())
            .map(|from| std::mem::replace(from, origin));
        let Some(from) = from.filter(|from| *from != origin) else {
            return (origin, Vec::new());
        };
        let popups = router
            .surfaces
            .iter()
            .filter(|(_, surface)| {
                surface.kind == SurfaceKind::GrabbingPopup
                    && (surface.visible || surface.rests)
                    && std::ptr::eq(surface.owner.as_ptr(), Rc::as_ptr(owner))
            })
            .map(|(key, _)| HWND(std::ptr::without_provenance_mut(*key)))
            .collect::<Vec<_>>();
        (from, popups)
    });
    for popup in popups {
        let mut rect = RECT::default();
        // SAFETY: Registered popups are live windows of this thread, and `rect`
        // is writable.
        if unsafe { GetWindowRect(popup, &raw mut rect) }.is_err() {
            continue;
        }
        // SAFETY: The same window, still live. A failure leaves it where it is.
        let _moved = unsafe {
            SetWindowPos(
                popup,
                None,
                rect.left + origin.x - from.x,
                rect.top + origin.y - from.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            )
        };
    }
}

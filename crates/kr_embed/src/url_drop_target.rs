//! External URL drop handler for sidebar and toolbar surfaces plus the
//! `url_drag_changed` ABI slot (`url_drop_target.cpp:1-106`,
//! `shell_view.cpp:2883-2899`, `abi_bridge.cpp:1046-1051`).
//!
//! Hooks into GPUI's existing `IDropTarget` registration via
//! `Window::set_external_text_drop_handler` (patch `0018`) instead of calling
//! `RegisterDragDrop` a second time, avoiding `DRAGDROP_E_ALREADYREGISTERED`
//! while preserving GPUI's file drop support.

use std::ffi::c_void;

use gpui::{ExternalTextDropEvent, Window};
use kr_abi_types::KrShellUI;
use kr_core::{core::geometry::Point, model::url_drop::is_dropped_web_url};
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::USER_DEFAULT_SCREEN_DPI},
};

use crate::{registry::ShellId, spike::with_shell};

pub(super) fn install(table: &mut KrShellUI) {
    table.url_drag_changed = Some(url_drag_changed_abi);
}

extern "C" fn url_drag_changed_abi(handle: *mut c_void, x: f32, y: f32, active: bool) -> bool {
    with_shell(handle, false, |shell| {
        #[cfg(feature = "embed-shell")]
        {
            if !x.is_finite() || !y.is_finite() {
                return false;
            }
            shell.update_url_drag(Point { x, y }, active)
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _unused = (shell, x, y, active);
            false
        }
    })
}

#[expect(
    unsafe_code,
    reason = "converts screen pixels from OLE drag callbacks to owner frame client DIPs"
)]
fn screen_to_frame_dip(frame: HWND, x: i32, y: i32) -> Point {
    let mut point = POINT { x, y };
    // SAFETY: Converts screen coordinates to client pixels of the live frame.
    let _ok = unsafe { ScreenToClient(frame, &raw mut point) };
    // SAFETY: Queries frame DPI on the UI thread.
    let dpi = unsafe { GetDpiForWindow(frame) };
    let scale = if dpi == 0 {
        1.0
    } else {
        dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
    };
    Point {
        x: point.x as f32 / scale,
        y: point.y as f32 / scale,
    }
}

/// Installs the URL drop fallback on a hosted chrome surface window.
pub(super) fn attach(window: &Window, frame: HWND, shell_id: ShellId) {
    window.set_external_text_drop_handler(Some(Box::new(move |event| match event {
        ExternalTextDropEvent::Entered { x, y } | ExternalTextDropEvent::Over { x, y } => {
            let point = screen_to_frame_dip(frame, x, y);
            #[cfg(feature = "embed-shell")]
            crate::spike::with_live(shell_id, |live| {
                let _accepted = live.update_url_drag(point, true);
            });
            #[cfg(not(feature = "embed-shell"))]
            let _unused = (shell_id, point);
            true
        }
        ExternalTextDropEvent::Left => {
            #[cfg(feature = "embed-shell")]
            crate::spike::with_live(shell_id, |live| {
                let _accepted = live.update_url_drag(Point::default(), false);
            });
            #[cfg(not(feature = "embed-shell"))]
            let _unused = shell_id;
            false
        }
        ExternalTextDropEvent::Dropped { candidates } => {
            let url = candidates
                .iter()
                .find(|candidate| is_dropped_web_url(candidate))
                .cloned();
            if let Some(url) = url {
                #[cfg(feature = "embed-shell")]
                crate::spike::with_live(shell_id, |live| {
                    let _accepted = live.update_url_drag(Point::default(), false);
                    live.drop_url(url);
                });
                #[cfg(not(feature = "embed-shell"))]
                let _unused = (shell_id, url);
                true
            } else {
                #[cfg(feature = "embed-shell")]
                crate::spike::with_live(shell_id, |live| {
                    let _accepted = live.update_url_drag(Point::default(), false);
                });
                false
            }
        }
    })));
}

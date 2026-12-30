//! Tells the scene when a window with glass moves, since the page under it
//! changes then.

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_NCDESTROY, WM_WINDOWPOSCHANGED},
    },
};

use super::worker::SurfaceId;
use crate::system_theme::notify_glass_changed;

/// Watches a window until it is dropped or the window is destroyed.
pub(super) struct MoveWatch {
    window: HWND,
    id: usize,
}

impl MoveWatch {
    pub(super) fn new(window: HWND, surface: SurfaceId) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "surfaces are counted up from one and Krypton runs in 64 bits"
        )]
        let id = surface.0 as usize;
        // SAFETY: `window` belongs to this thread, and `watch_proc` holds no
        // state that could outlive it.
        let watched = unsafe { SetWindowSubclass(window, Some(watch_proc), id, 0) };
        if !watched.as_bool() {
            log::warn!("glass: a window's moves can't be followed");
        }
        Self { window, id }
    }
}

impl Drop for MoveWatch {
    fn drop(&mut self) {
        // SAFETY: Removing a subclass from a destroyed window only fails.
        let _removed = unsafe { RemoveWindowSubclass(self.window, Some(watch_proc), self.id) };
    }
}

unsafe extern "system" fn watch_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_WINDOWPOSCHANGED => notify_glass_changed(),
        WM_NCDESTROY => {
            // SAFETY: This is the window's own thread, in its last message.
            let _removed = unsafe { RemoveWindowSubclass(window, Some(watch_proc), id) };
        }
        _ => {}
    }
    // SAFETY: Passes the message on unchanged.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

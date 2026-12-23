//! Moves the browser window for a press the chrome turned into a drag.

#![expect(unsafe_code, reason = "hands the pointer to the frame's own move loop")]

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::ReleaseCapture,
        WindowsAndMessaging::{GetMessagePos, HTCAPTION, PostMessageW, SC_MOVE, WM_SYSCOMMAND},
    },
};

/// Starts the system's window move, as a press on the title bar would.
///
/// The loop runs from the message queue, never inside the pointer event that
/// asked for it. It ends with the button's release, which it keeps.
pub(super) fn start(frame: HWND) {
    // SAFETY: This only gives up a capture this UI thread's own chrome took.
    if let Err(error) = unsafe { ReleaseCapture() } {
        log::debug!("window move: could not release the pointer: {error}");
    }
    // SAFETY: Reads the position of the message being handled.
    let position = unsafe { GetMessagePos() };
    let command = usize::try_from(SC_MOVE | HTCAPTION).unwrap_or_default();
    let position = isize::try_from(position).unwrap_or_default();
    // SAFETY: Posts plain values to a frame owned by this UI thread.
    let posted = unsafe {
        PostMessageW(
            Some(frame),
            WM_SYSCOMMAND,
            WPARAM(command),
            LPARAM(position),
        )
    };
    if let Err(error) = posted {
        log::warn!("window move: could not start: {error}");
    }
}

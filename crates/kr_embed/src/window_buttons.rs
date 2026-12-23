//! The pointer over the window buttons a joined toolbar draws. The system owns
//! their input, so the toolbar is told where the pointer is
//! (`RefreshJoinedCaptionPointer`, `shell_view.cpp:3746-3772`).

#![expect(
    unsafe_code,
    reason = "reads the cursor, the window under it and the primary button on the UI thread"
)]

use kr_core::core::geometry::Point;
use kr_shell::WindowButtonPointer;
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, GetSystemMetrics, SM_SWAPBUTTON, WindowFromPoint,
        },
    },
};

use crate::{native_input::InputState, snapshot::ShellSnapshot};

/// The button under the pointer, while the window is active and not being
/// moved, sized or driven through a menu.
pub(super) fn pointer(snapshot: &ShellSnapshot, input: &InputState) -> Option<WindowButtonPointer> {
    if !snapshot.joined_captions()
        || input.in_size_move()
        || input.in_sdk_move_size()
        || input.in_menu_loop()
    {
        return None;
    }
    // SAFETY: Reads the foreground window, which may be null and is only compared.
    if !input.owns_window(unsafe { GetForegroundWindow() }) {
        return None;
    }
    let mut cursor = POINT::default();
    // SAFETY: The point slot is writable.
    unsafe { GetCursorPos(&raw mut cursor) }.ok()?;
    // SAFETY: A window query at a point has no preconditions.
    if !input.owns_window(unsafe { WindowFromPoint(cursor) }) {
        return None;
    }
    // SAFETY: The frame is live on this UI thread and the point is writable.
    if !unsafe { ScreenToClient(input.frame(), &raw mut cursor) }.as_bool() {
        return None;
    }
    let scale = snapshot.window.scale_factor;
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let point = Point {
        x: cursor.x as f32 / scale,
        y: cursor.y as f32 / scale,
    };
    let button = snapshot
        .window_buttons()
        .iter()
        .position(|targets| targets.iter().any(|target| target.contains(point)))?;
    // SAFETY: System metric queries have no preconditions.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let primary = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    // SAFETY: Key state queries have no preconditions.
    let pressed = unsafe { GetAsyncKeyState(i32::from(primary.0)) } < 0;
    Some(WindowButtonPointer { button, pressed })
}

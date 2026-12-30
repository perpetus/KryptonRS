//! The pointer over the window buttons a joined toolbar draws. The system owns
//! their input, so the toolbar is told where the pointer is
//! (`RefreshJoinedCaptionPointer`, `shell_view.cpp:3746-3772`).

use kr_core::core::geometry::Point;
use kr_shell::WindowButtonPointer;

use crate::{input::InputState, platform, snapshot::ShellSnapshot};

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
    let screen = platform::cursor_position()?;
    let cursor = platform::screen_to_client(input.frame(), screen)?;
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
    // Finding the window under the pointer costs the most, so it comes last.
    if !input.owns_window(platform::foreground_window())
        || !input.owns_window(platform::window_at(screen))
    {
        return None;
    }
    let pressed = platform::primary_button_pressed();
    Some(WindowButtonPointer { button, pressed })
}

//! Compiling native-operation placeholders shared by Linux and macOS until hosting lands.

use std::io;

use gpui::{App, EntityId, Window};
use kr_core::core::geometry::Point;

use super::NativeWindow;

#[cfg(not(target_os = "linux"))]
pub(crate) mod input;
pub(crate) mod windowing;
#[cfg(not(target_os = "linux"))]
pub(crate) use windowing::{hosted_window, native_titlebar};
#[cfg(not(target_os = "linux"))]
pub(crate) use windowing::{popup_backdrop, window_move};
pub(crate) use windowing::{settings_window, tool_window};

/// Keeps the ABI probe and creation disabled while native hosting is incomplete.
pub(crate) const AVAILABLE: bool = false;
pub(crate) const BASE_DPI: u32 = 96;
pub(crate) const SHARE_NAME: &str = "page share";

#[derive(Clone, Copy)]
pub(crate) struct NativePoint {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "native UI hosting is unavailable",
    )
}

/// Hosted application lifecycle while attachment is unavailable.
pub(crate) mod runtime {
    use gpui::ApplicationHandle;
    use std::{io, rc::Rc};

    use super::{NativeWindow, unavailable};

    /// No backend is attached, so no graphics warm-up is scheduled.
    pub(crate) fn warm_up_graphics() {}
    /// The placeholder never starts a runtime.
    pub(crate) fn is_terminated() -> bool {
        false
    }
    /// No attached application can be returned.
    pub(crate) fn attached_app() -> Option<Rc<ApplicationHandle>> {
        None
    }
    /// Foreign-loop startup needs the platform's GPUI hosting entry point.
    pub(crate) fn attach(_frame: NativeWindow) -> gpui::Result<Rc<ApplicationHandle>> {
        Err(unavailable().into())
    }
    /// There is no runtime to release.
    pub(crate) fn shutdown() -> io::Result<()> {
        Ok(())
    }
}

/// System share integration is unavailable on this backend.
pub(crate) struct PageShare;

impl PageShare {
    /// No system share UI is connected.
    pub(crate) fn is_supported() -> bool {
        false
    }
    /// There is no native share request to retain.
    pub(crate) fn show(_frame: NativeWindow, _url: &str, _title: &str) -> io::Result<Self> {
        Err(unavailable())
    }
}

/// Native debug output is unavailable. The shared logger handles stderr.
pub(crate) fn debug_output(_line: &[u8]) {}
/// Modifier state is unavailable until input hooks are connected.
pub(crate) fn shift_pressed() -> bool {
    false
}
/// Primary button state is unavailable until input hooks are connected.
pub(crate) fn primary_button_pressed() -> bool {
    false
}
/// The native cursor query is unavailable.
pub(crate) fn cursor_position() -> Option<NativePoint> {
    None
}
/// Native coordinate conversion is unavailable.
pub(crate) fn screen_to_client(_frame: NativeWindow, _point: NativePoint) -> Option<NativePoint> {
    None
}
/// Native hit testing is unavailable.
pub(crate) fn window_at(_point: NativePoint) -> NativeWindow {
    NativeWindow::default()
}
/// There is no tracked foreground window.
pub(crate) fn foreground_window() -> NativeWindow {
    NativeWindow::default()
}
/// There is no tracked pointer capture.
pub(crate) fn capture_window() -> NativeWindow {
    NativeWindow::default()
}
/// Native maximize state is unavailable.
pub(crate) fn window_zoomed(_window: NativeWindow) -> bool {
    false
}
/// Identifies the unavailable value returned by native window queries.
pub(crate) fn window_invalid(window: NativeWindow) -> bool {
    window == NativeWindow::default()
}
/// No hosted window is visible.
pub(crate) fn window_visible(_window: NativeWindow) -> bool {
    false
}
/// No native DPI value is available.
pub(crate) fn window_dpi(_window: NativeWindow) -> u32 {
    0
}
/// No child surfaces are mounted.
pub(crate) fn first_child(_window: NativeWindow) -> Option<NativeWindow> {
    None
}
/// No sibling surfaces are mounted.
pub(crate) fn next_sibling(_window: NativeWindow) -> Option<NativeWindow> {
    None
}
/// No sibling surfaces are mounted.
pub(crate) fn previous_sibling(_window: NativeWindow) -> Option<NativeWindow> {
    None
}
/// No native surface exists to hide.
pub(crate) fn hide_window(_window: NativeWindow) {}
/// No native surface exists to show.
pub(crate) fn show_surface(_window: NativeWindow) {}
/// Hosted surface placement needs native parenting.
pub(crate) fn place_surface(
    _window: NativeWindow,
    _left: i32,
    _top: i32,
    _width: i32,
    _height: i32,
) -> io::Result<()> {
    Err(unavailable())
}
/// Popup anchor placement needs native parenting.
pub(crate) fn place_popup_anchor(_window: NativeWindow, _left: i32, _top: i32) -> io::Result<()> {
    Err(unavailable())
}
/// Hosted sibling ordering needs native parenting.
pub(crate) fn stack_after(_window: NativeWindow, _after: Option<NativeWindow>) -> io::Result<()> {
    Err(unavailable())
}
/// Popup anchor coordinates require native window conversion.
pub(crate) fn popup_parent_origin(
    _window: &Window,
    _child: NativeWindow,
    _frame: NativeWindow,
) -> Option<(f32, f32)> {
    None
}
/// There is no native popup to configure.
pub(crate) fn configure_notification_popup(_window: NativeWindow, _interactive: bool) {}
/// No native drop callbacks arrive while hosting is unavailable.
pub(crate) fn drop_point(_frame: NativeWindow, _x: i32, _y: i32) -> Point {
    Point::default()
}
/// Clipboard link URLs require native clipboard integration.
pub(crate) fn new_clipboard_link() -> Option<String> {
    None
}
/// No native backdrops are attached.
pub(crate) fn sync_window_backdrops(_owner: EntityId, _cx: &mut App) {}

//! Compile-time platform interface for the embedded shell.

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod backend;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod backend;

#[cfg(windows)]
#[path = "windows/call_stack.rs"]
mod call_stack;
#[cfg(unix)]
#[path = "unix/call_stack.rs"]
mod call_stack;

pub(crate) use call_stack::call_stack;

pub(crate) use backend::{
    AVAILABLE, BASE_DPI, NAME, NativeWindow, PageShare, SHARE_NAME, WindowKey, capture_window,
    configure_notification_popup, cursor_position, debug_output, drop_point, first_child,
    foreground_window, hide_window, hosted_window, input, native_handle, native_titlebar,
    new_clipboard_link, next_sibling, place_popup_anchor, popup_backdrop, popup_parent_origin,
    previous_sibling, primary_button_pressed, runtime, screen_to_client, settings_window,
    shift_pressed, show_surface, stack_after, sync_window_backdrops, tool_window, window_at,
    window_dpi, window_invalid, window_key, window_move, window_visible, window_zoomed,
};

#[cfg(not(target_os = "linux"))]
pub(crate) use backend::{parent_window, place_surface};

#[cfg(target_os = "linux")]
pub(crate) use backend::abi as linux_abi;
#[cfg(target_os = "linux")]
pub(crate) use backend::{
    find_clipboard_link, place_surface_dips, stack_surfaces, tool_window_parent,
};

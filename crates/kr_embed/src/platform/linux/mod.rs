//! Linux shell frames and their host-owned Wayland parents.

use std::{
    ffi::{CStr, c_ulong, c_void},
    num::NonZeroU32,
    ptr::NonNull,
};

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) mod abi;
pub(crate) mod input;
pub(crate) mod native_titlebar;
pub(crate) mod runtime;
#[path = "../unsupported/mod.rs"]
mod unsupported;
mod window;
pub(crate) use unsupported::{
    BASE_DPI, PageShare, SHARE_NAME, capture_window, configure_notification_popup, cursor_position,
    debug_output, drop_point, first_child, foreground_window, new_clipboard_link, next_sibling,
    popup_backdrop, previous_sibling, primary_button_pressed, screen_to_client, settings_window,
    shift_pressed, stack_after, sync_window_backdrops, tool_window, window_at, window_invalid,
    window_move, window_zoomed,
};
pub(crate) use window::{
    hide_window, hosted_window, place_popup_anchor, place_surface_dips, popup_parent_origin,
    show_surface, window_dpi, window_visible,
};

pub(crate) const NAME: &CStr = c"linux";
pub(crate) const AVAILABLE: bool = true;

/// A native Linux window or the absence of a window in an input query.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum NativeWindow {
    #[default]
    None,
    Frame(crate::registry::ShellId),
    Wayland(NonNull<c_void>),
    Xlib(c_ulong),
    Xcb(NonZeroU32),
}

/// Extracts the surface or window ID from an existing GPUI window.
pub(crate) fn native_handle(window: &Window) -> Option<NativeWindow> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Wayland(handle) => Some(NativeWindow::Wayland(handle.surface)),
        RawWindowHandle::Xlib(handle) if handle.window != 0 => {
            Some(NativeWindow::Xlib(handle.window))
        }
        RawWindowHandle::Xcb(handle) => Some(NativeWindow::Xcb(handle.window)),
        _ => None,
    }
}

pub(crate) type WindowKey = NativeWindow;

/// Returns the native handle's stable key for surface registration.
pub(crate) fn window_key(window: NativeWindow) -> WindowKey {
    window
}

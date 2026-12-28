//! Linux shell frames and their host-owned Wayland parents.
#![expect(
    clippy::unnecessary_wraps,
    clippy::unused_self,
    reason = "every platform offers the shared code the same functions"
)]

use std::{
    ffi::{CStr, c_ulong, c_void},
    num::NonZeroU32,
    ptr::NonNull,
};

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) mod abi;
pub(crate) mod input;
mod date_text;
mod library_calendar;
pub(crate) mod native_titlebar;
mod pointer;
pub(crate) mod popup_backdrop;
pub(crate) mod runtime;
mod services;
#[path = "../unsupported/mod.rs"]
mod unsupported;
mod window;
mod window_drag;
pub(crate) use pointer::{
    capture_window, cursor_position, foreground_window, primary_button_pressed, screen_to_client,
    shift_pressed, window_at, window_zoomed,
};
pub(crate) use services::find_clipboard_link;
pub(crate) use unsupported::{
    BASE_DPI, NativePoint, PageShare, SHARE_NAME, debug_output, drop_point, first_child,
    new_clipboard_link, next_sibling, previous_sibling, settings_window, stack_after,
    sync_window_backdrops, tool_window, window_invalid,
};
pub(crate) use window::{
    configure_notification_popup, hide_window, hosted_window, place_popup_anchor,
    place_surface_dips, popup_parent_origin, show_surface, stack_surfaces, tool_window_parent,
    window_dpi, window_visible,
};
pub(crate) use window_drag::window_move;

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
    let handle = HasWindowHandle::window_handle(window).ok()?.as_raw();
    if let RawWindowHandle::Wayland(handle) = handle {
        Some(NativeWindow::Wayland(handle.surface))
    } else if let RawWindowHandle::Xcb(handle) = handle {
        Some(NativeWindow::Xcb(handle.window))
    } else if let RawWindowHandle::Xlib(handle) = handle
        && handle.window != 0
    {
        Some(NativeWindow::Xlib(handle.window))
    } else {
        None
    }
}

pub(crate) type WindowKey = NativeWindow;

/// Returns the native handle's stable key for surface registration.
pub(crate) fn window_key(window: NativeWindow) -> WindowKey {
    window
}

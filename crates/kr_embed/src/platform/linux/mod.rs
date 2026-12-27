//! Linux native handles. Native hosting will supply the browser parent contract.

use std::{
    ffi::{CStr, c_ulong, c_void},
    num::NonZeroU32,
    ptr::NonNull,
};

use gpui::Window;
use kr_abi_types::{KrResult, KrResult_KR_ERR_UNSUPPORTED};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[path = "../unsupported/mod.rs"]
mod unsupported;
pub(crate) use unsupported::{
    AVAILABLE, BASE_DPI, PageShare, SHARE_NAME, capture_window, configure_notification_popup,
    cursor_position, debug_output, drop_point, first_child, foreground_window, hide_window,
    hosted_window, input, native_titlebar, new_clipboard_link, next_sibling, place_popup_anchor,
    place_surface, popup_backdrop, popup_parent_origin, previous_sibling, primary_button_pressed,
    runtime, screen_to_client, settings_window, shift_pressed, show_surface, stack_after,
    sync_window_backdrops, tool_window, window_at, window_dpi, window_invalid, window_move,
    window_visible, window_zoomed,
};

pub(crate) const NAME: &CStr = c"linux";

/// A native Linux window or the absence of a window in an input query.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum NativeWindow {
    #[default]
    None,
    Wayland(NonNull<c_void>),
    Xlib(c_ulong),
    Xcb(NonZeroU32),
}

/// The Linux parent descriptor still needs to be added to the host contract.
pub(crate) fn parent_window(_parent: *mut c_void) -> Result<NativeWindow, KrResult> {
    Err(KrResult_KR_ERR_UNSUPPORTED)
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

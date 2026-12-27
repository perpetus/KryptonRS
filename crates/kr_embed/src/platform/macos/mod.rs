//! AppKit native handles for the hosted module boundary.

use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
};

use gpui::Window;
use kr_abi_types::{KrResult, KrResult_KR_ERR_INVALID_ARGUMENT};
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

pub(crate) const NAME: &CStr = c"macos";

/// A borrowed AppKit view, without retain or release obligations.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) struct NativeWindow(Option<NonNull<c_void>>);

/// Validates the non-null NSView pointer supplied by the host.
pub(crate) fn parent_window(parent: *mut c_void) -> Result<NativeWindow, KrResult> {
    let view = NonNull::new(parent).ok_or(KrResult_KR_ERR_INVALID_ARGUMENT)?;
    Ok(NativeWindow(Some(view)))
}

/// Extracts the NSView pointer from an existing GPUI window.
pub(crate) fn native_handle(window: &Window) -> Option<NativeWindow> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(NativeWindow(Some(handle.ns_view)))
}

pub(crate) type WindowKey = NativeWindow;

/// Returns the native handle's stable key for surface registration.
pub(crate) fn window_key(window: NativeWindow) -> WindowKey {
    window
}

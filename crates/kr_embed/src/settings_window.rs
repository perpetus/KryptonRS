//! Settings-specific Win32 window rules layered on top of
//! [`crate::tool_window::ToolWindowHandle`] (`settings_window.cpp:350-351,
//! 417-420, 876-896`).

#![expect(
    unsafe_code,
    reason = "strips maximize/minimize styles, centers Settings on owner monitor, and hands activation back before hide"
)]

use std::mem::size_of;

use kr_core::{core::geometry::Rect, presentation::settings::geometry::settings_window_bounds};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GA_ROOT, GWL_STYLE, GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
        SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX,
    },
};

use crate::tool_window::ToolWindowConfig;

#[expect(
    clippy::cast_possible_truncation,
    reason = "screen coordinates rounded from finite DIPs fit in i32"
)]
fn rounded_px(value: f32) -> i32 {
    value.round() as i32
}

/// Strips `WS_MAXIMIZEBOX | WS_MINIMIZEBOX` so Settings behaves like KryptonUI's
/// fixed-chrome tool window (`settings_window.cpp:350-351`).
pub(super) fn apply_settings_styles(hwnd: HWND) {
    let Ok(strip_mask) = isize::try_from(WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0) else {
        return;
    };
    // SAFETY: Valid owned top-level window on the calling UI thread.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    let stripped = style & !strip_mask;
    if stripped != style {
        // SAFETY: Valid owned top-level window on the calling UI thread.
        let _prev = unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, stripped) };
        // SAFETY: Applies the non-client frame change without moving, resizing, or activating.
        drop(unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        });
    }
}

/// Centers `hwnd` over `frame` inside the monitor work area using
/// `kr_core::presentation::settings::geometry::settings_window_bounds`
/// (`settings_window.cpp:417-420`).
pub(super) fn center_settings_on_owner(hwnd: HWND, frame: HWND) {
    let scale = ToolWindowConfig::scale_for(frame);
    if !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let mut owner_rect = RECT::default();
    // SAFETY: Queries the live owner frame rectangle on the UI thread.
    if unsafe { GetWindowRect(frame, &raw mut owner_rect) }.is_err() {
        return;
    }
    // SAFETY: Queries the nearest monitor for the owner frame.
    let monitor = unsafe { MonitorFromWindow(frame, MONITOR_DEFAULTTONEAREST) };
    let Ok(cb_size) = u32::try_from(size_of::<MONITORINFO>()) else {
        return;
    };
    let mut info = MONITORINFO {
        cbSize: cb_size,
        ..MONITORINFO::default()
    };
    // SAFETY: `cbSize` is initialized above before calling `GetMonitorInfoW`.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        return;
    }
    let to_dip = |rect: RECT| Rect {
        x: rect.left as f32 / scale,
        y: rect.top as f32 / scale,
        width: (rect.right - rect.left).max(0) as f32 / scale,
        height: (rect.bottom - rect.top).max(0) as f32 / scale,
    };
    let placed = settings_window_bounds(to_dip(owner_rect), to_dip(info.rcWork));
    let x = rounded_px(placed.x * scale);
    let y = rounded_px(placed.y * scale);
    let w = rounded_px((placed.width * scale).max(1.0));
    let h = rounded_px((placed.height * scale).max(1.0));
    // SAFETY: Repositions Settings without activating it (activation runs on show).
    drop(unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) });
}

/// Returns activation to the owner frame *before* hiding Settings so Windows
/// never activates an unrelated window in z-order (`settings_window.cpp:876-896`,
/// AGENTS.md popup focus rule).
pub(super) fn hand_back_before_hide(hwnd: HWND, frame: HWND) {
    // SAFETY: Read-only foreground query on the UI thread.
    if unsafe { GetForegroundWindow() } == hwnd {
        // SAFETY: Queries the root owner window for `frame`.
        let root = unsafe { GetAncestor(frame, GA_ROOT) };
        let target = if root.0.is_null() { frame } else { root };
        if !target.0.is_null() {
            // SAFETY: Returns activation to the owner frame before hiding Settings.
            let _foreground = unsafe { SetForegroundWindow(target) };
        }
    }
    // SAFETY: Hides Settings after any foreground hand-back above.
    let _was_visible = unsafe { ShowWindow(hwnd, SW_HIDE) };
}

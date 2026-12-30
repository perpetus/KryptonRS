//! Win32 operations for hosted chrome and the foreign UI loop.
#![expect(
    unsafe_code,
    reason = "Win32 queries and updates on live UI-thread handles"
)]

pub(crate) mod hosted_window;
pub(crate) mod input;
pub(crate) mod native_titlebar;
pub(crate) mod popup_backdrop;
mod reveal_material;
pub(crate) mod runtime;
pub(crate) mod settings_window;
pub(crate) mod tool_window;
pub(crate) mod window_move;

use std::{
    ffi::{CStr, c_void},
    io,
};

use gpui::Window;
use kr_abi_types::{KrResult, KrResult_KR_ERR_INVALID_ARGUMENT};
use kr_core::core::geometry::Point;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT},
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        System::Diagnostics::Debug::OutputDebugStringA,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetCapture, GetKeyState, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
            },
            WindowsAndMessaging::{
                GW_CHILD, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow,
                GetSystemMetrics, GetWindow, GetWindowLongPtrW, HWND_TOP, IsWindowVisible,
                IsZoomed, LWA_ALPHA, SM_SWAPBUTTON, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
                SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                USER_DEFAULT_SCREEN_DPI, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
                WindowFromPoint,
            },
        },
    },
    core::PCSTR,
};

pub(crate) use kr_platform_win::new_clipboard_link;
pub(crate) use kr_platform_win::winappsdk::sync_window_backdrops;

/// Native browser or chrome window on the host UI thread.
pub(crate) type NativeWindow = HWND;
pub(crate) type NativePoint = POINT;
pub(crate) type WindowKey = usize;

/// Uses the original HWND identity for surface registration.
pub(crate) fn window_key(window: NativeWindow) -> WindowKey {
    window.0.addr()
}

pub(crate) const NAME: &CStr = c"windows";
pub(crate) const AVAILABLE: bool = true;
pub(crate) const BASE_DPI: u32 = USER_DEFAULT_SCREEN_DPI;

/// Retains the platform share request for as long as the shell owns it.
pub(crate) struct PageShare {
    _request: kr_platform_win::PageShare,
}

impl PageShare {
    pub(crate) fn is_supported() -> bool {
        kr_platform_win::PageShare::is_supported()
    }

    pub(crate) fn show(frame: NativeWindow, url: &str, title: &str) -> io::Result<Self> {
        kr_platform_win::PageShare::show(frame, url, title)
            .map(|request| Self { _request: request })
            .map_err(io::Error::other)
    }
}

pub(crate) const SHARE_NAME: &str = "Windows Share";

pub(crate) fn parent_window(parent: *mut c_void) -> Result<NativeWindow, KrResult> {
    if parent.is_null() {
        return Err(KrResult_KR_ERR_INVALID_ARGUMENT);
    }
    Ok(HWND(parent))
}

pub(crate) fn native_handle(window: &Window) -> Option<NativeWindow> {
    let raw = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut c_void))
}

pub(crate) fn debug_output(line: &[u8]) {
    if line.last() == Some(&0) {
        // SAFETY: The terminated buffer remains live until the debugger call returns.
        unsafe { OutputDebugStringA(PCSTR(line.as_ptr())) };
    }
}

pub(crate) fn shift_pressed() -> bool {
    // SAFETY: Read-only key-state query on the current UI thread.
    unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

pub(crate) fn primary_button_pressed() -> bool {
    // SAFETY: System metric and key-state queries have no preconditions.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let primary = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    // SAFETY: Queries the selected virtual key without changing its state.
    unsafe { GetAsyncKeyState(i32::from(primary.0)) < 0 }
}

pub(crate) fn cursor_position() -> Option<NativePoint> {
    let mut cursor = POINT::default();
    // SAFETY: The point slot is writable.
    unsafe { GetCursorPos(&raw mut cursor) }.ok()?;
    Some(cursor)
}

pub(crate) fn screen_to_client(frame: NativeWindow, mut point: NativePoint) -> Option<NativePoint> {
    // SAFETY: The frame belongs to the calling UI thread and the point is writable.
    unsafe { ScreenToClient(frame, &raw mut point) }
        .as_bool()
        .then_some(point)
}

pub(crate) fn window_at(point: NativePoint) -> NativeWindow {
    // SAFETY: A read-only window query at an initialized screen point.
    unsafe { WindowFromPoint(point) }
}

pub(crate) fn foreground_window() -> NativeWindow {
    // SAFETY: Read-only UI-thread query.
    unsafe { GetForegroundWindow() }
}

pub(crate) fn capture_window() -> NativeWindow {
    // SAFETY: Read-only query on the current UI thread.
    unsafe { GetCapture() }
}

pub(crate) fn window_zoomed(frame: NativeWindow) -> bool {
    // SAFETY: Only reads the zoom state of a live frame.
    unsafe { IsZoomed(frame) }.as_bool()
}

pub(crate) fn window_invalid(window: NativeWindow) -> bool {
    window.is_invalid()
}

pub(crate) fn window_visible(window: NativeWindow) -> bool {
    // SAFETY: Only reads visibility on the owning UI thread.
    unsafe { IsWindowVisible(window) }.as_bool()
}

pub(crate) fn window_dpi(window: NativeWindow) -> u32 {
    // SAFETY: Only reads the DPI of a live window.
    unsafe { GetDpiForWindow(window) }
}

pub(crate) fn first_child(window: NativeWindow) -> Option<NativeWindow> {
    // SAFETY: Reads child order on the owning UI thread.
    unsafe { GetWindow(window, GW_CHILD) }.ok()
}

pub(crate) fn next_sibling(window: NativeWindow) -> Option<NativeWindow> {
    // SAFETY: Reads the sibling order on the owning UI thread.
    unsafe { GetWindow(window, GW_HWNDNEXT) }.ok()
}

pub(crate) fn previous_sibling(window: NativeWindow) -> Option<NativeWindow> {
    // SAFETY: Reads the sibling order on the owning UI thread.
    unsafe { GetWindow(window, GW_HWNDPREV) }
        .ok()
        .filter(|prev| !prev.is_invalid())
}

pub(crate) fn hide_window(window: NativeWindow) {
    // SAFETY: The caller owns this live window on the UI thread.
    let _was_visible = unsafe { ShowWindow(window, SW_HIDE) };
}

pub(crate) fn show_surface(window: NativeWindow) {
    // SAFETY: The caller owns this live hosted child on the UI thread.
    let _was_visible = unsafe { ShowWindow(window, SW_SHOWNA) };
}

pub(crate) fn place_surface(
    window: NativeWindow,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) -> io::Result<()> {
    // SAFETY: The live hosted child belongs to this thread. Bounds are in parent-client pixels.
    unsafe {
        SetWindowPos(
            window,
            None,
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    }
    .map_err(io::Error::other)
}

pub(crate) fn place_popup_anchor(window: NativeWindow, left: i32, top: i32) -> io::Result<()> {
    // SAFETY: The caller owns this live 1x1 hosted child on the UI thread.
    unsafe {
        SetWindowPos(
            window,
            None,
            left,
            top,
            1,
            1,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        )
    }
    .map_err(io::Error::other)
}

pub(crate) fn stack_after(window: NativeWindow, after: Option<NativeWindow>) -> io::Result<()> {
    // SAFETY: Both windows belong to this thread and share a parent.
    unsafe {
        SetWindowPos(
            window,
            Some(after.unwrap_or(HWND_TOP)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
    .map_err(io::Error::other)
}

pub(crate) fn popup_parent_origin(
    window: &Window,
    hwnd: NativeWindow,
    frame: NativeWindow,
) -> Option<(f32, f32)> {
    let mut origin = POINT::default();
    // SAFETY: Both windows belong to this UI thread and the point is writable.
    if !unsafe { ClientToScreen(hwnd, &raw mut origin) }.as_bool() {
        return None;
    }
    // SAFETY: The registered frame is live and origin is writable.
    if !unsafe { ScreenToClient(frame, &raw mut origin) }.as_bool() {
        return None;
    }
    let scale = window.scale_factor();
    Some((origin.x as f32 / scale, origin.y as f32 / scale))
}

pub(crate) fn configure_notification_popup(hwnd: NativeWindow, interactive: bool) {
    // Passive display-only popups (`tab_preview`, `notification`) never take
    // focus and pass every pointer event straight through to the page/chrome
    // below (`fast/popup_host/panel.rs:6`, `tab_preview_surface.cpp:31-33`).
    // SAFETY: Reads extended window styles on a popup owned by this UI thread.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let (Ok(ex_flags), Ok(transparent)) = (
        isize::try_from(WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0),
        isize::try_from(WS_EX_TRANSPARENT.0),
    ) else {
        return;
    };
    let next = if interactive {
        (ex | ex_flags) & !transparent
    } else {
        ex | ex_flags | transparent
    };
    // SAFETY: Updates extended window styles on a popup owned by this UI thread.
    let _prev = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) };
    // A layered DirectComposition window draws nothing until given an alpha
    // (`fast/popup_host/panel.rs:116-117`).
    // SAFETY: Configures full opacity on the layered popup owned by this UI thread.
    let _alpha = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) };
    // SAFETY: Applies the updated frame styles without moving, resizing, or activating.
    let _applied = unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    };
}

pub(crate) fn drop_point(frame: NativeWindow, x: i32, y: i32) -> Point {
    let mut point = POINT { x, y };
    // SAFETY: Converts screen coordinates to client pixels of the live frame.
    let _ok = unsafe { ScreenToClient(frame, &raw mut point) };
    // SAFETY: Queries frame DPI on the UI thread.
    let dpi = unsafe { GetDpiForWindow(frame) };
    let scale = if dpi == 0 {
        1.0
    } else {
        dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
    };
    Point {
        x: point.x as f32 / scale,
        y: point.y as f32 / scale,
    }
}

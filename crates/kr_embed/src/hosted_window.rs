//! Native parentage and GPUI options for embedded chrome surfaces.

#![cfg_attr(
    not(feature = "embed-shell"),
    expect(unsafe_code, reason = "creates and owns a Win32 island input host")
)]
#![cfg_attr(
    not(feature = "embed-shell"),
    allow(
        clippy::print_stderr,
        reason = "reports native teardown errors to the host console"
    )
)]

use std::{io, num::NonZeroIsize};

use gpui::{Bounds, Pixels, WindowBackgroundAppearance, WindowBounds, WindowOptions};
use windows::Win32::Foundation::HWND;
#[cfg(not(feature = "embed-shell"))]
use windows::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, LPARAM, LRESULT, WPARAM,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, HTTRANSPARENT, MA_NOACTIVATE,
            RegisterClassW, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
            WS_CLIPSIBLINGS, WS_EX_NOREDIRECTIONBITMAP, WS_VISIBLE,
        },
    },
    core::{Error, PCWSTR, w},
};

#[cfg(not(feature = "embed-shell"))]
const ISLAND_CLASS: PCWSTR = w!("Krypton.Embed.IslandInputHost");

#[cfg(not(feature = "embed-shell"))]
pub(super) struct Island(HWND);

#[cfg(not(feature = "embed-shell"))]
impl Island {
    pub(super) fn new(frame: HWND) -> windows::core::Result<Self> {
        // SAFETY: A null name selects the host executable, which outlives the class.
        let module = unsafe { GetModuleHandleW(None) }?;
        let class = WNDCLASSW {
            hInstance: HINSTANCE(module.0),
            lpszClassName: ISLAND_CLASS,
            lpfnWndProc: Some(island_proc),
            ..Default::default()
        };
        // SAFETY: The class name and the resident DLL's window procedure have static lifetimes.
        let registered = unsafe { RegisterClassW(&raw const class) };
        // SAFETY: Read the calling thread's error immediately after the failed registration.
        if registered == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        // SAFETY: Attachment checked that the parent belongs to this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                ISLAND_CLASS,
                None,
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                Some(frame),
                None,
                Some(class.hInstance),
                None,
            )
        }?;
        Ok(Self(hwnd))
    }

    pub(super) const fn hwnd(&self) -> HWND {
        self.0
    }
}

#[cfg(not(feature = "embed-shell"))]
impl Drop for Island {
    fn drop(&mut self) {
        // SAFETY: A shell owns the island and releases it on its creating thread.
        if let Err(error) = unsafe { DestroyWindow(self.0) } {
            eprintln!("embed: destroying the island failed: {error}");
        }
    }
}

pub(super) fn hosted_options(parent: HWND, bounds: Bounds<Pixels>) -> io::Result<WindowOptions> {
    let parent = NonZeroIsize::new(parent.0 as isize)
        .ok_or_else(|| io::Error::other("a hosted surface requires a native parent"))?;
    Ok(WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        native_child_parent: Some(parent),
        topmost_direct_composition: true,
        // Hosted surfaces are transparent like KryptonUI's islands: the host
        // paints the backdrop below, and a reveal's shadow margin shows the
        // page. An opaque window clears every frame to white.
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        // A child window is never the active window, so the default inactive
        // limit would hold every hosted surface, reveals included, at 30 fps.
        // Islands render every frame they have work for, like the page.
        inactive_frame_interval: None,
        ..WindowOptions::default()
    })
}

#[cfg(not(feature = "embed-shell"))]
unsafe extern "system" fn island_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or_default()),
        // SAFETY: Forward the callback's unchanged Win32 parameters.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

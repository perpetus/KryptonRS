//! Reusable owned top-level Win32 tool-window setup for Settings, Task Manager,
//! and Site Permissions (`browser_tools_window.cpp:56-91, 257-286, 612-620`).
//!
//! Each tool window is an owned top-level window (`GWLP_HWNDPARENT = frame`),
//! resized to DPI-scaled DIPs with a minimum track size, kept hidden instead of
//! destroyed on close, registered with [`InputState`], and queues a hover
//! refresh after hiding (AGENTS.md "Hidden windows and stale popups").

#![expect(
    unsafe_code,
    reason = "configures Win32 owner, DWM titlebar theme, min-size subclass, and show/hide"
)]

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    mem::ManuallyDrop,
    rc::Rc,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, SetLastError, WPARAM},
        Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWLP_HWNDPARENT, IsWindow, MINMAXINFO, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
                ShowWindow, USER_DEFAULT_SCREEN_DPI, WM_CLOSE, WM_GETMINMAXINFO, WM_NCDESTROY,
            },
        },
    },
    core::BOOL,
};

use crate::{
    input::{InputState, SurfaceKind},
    platform::input::SurfaceRegistration,
};

const TOOL_WINDOW_SUBCLASS_ID: usize = 0x4B52_5457; // "KRTW"

/// Geometry and initial theme parameters for an owned top-level tool window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ToolWindowConfig {
    pub(crate) width_dip: f32,
    pub(crate) height_dip: f32,
    pub(crate) min_width_dip: f32,
    pub(crate) min_height_dip: f32,
    pub(crate) dark: bool,
    pub(crate) high_contrast: bool,
}

impl ToolWindowConfig {
    /// Returns whether two configs differ only in size/theme fields.
    #[must_use]
    pub(crate) fn scale_for(frame: HWND) -> f32 {
        // SAFETY: Queries the DPI of the live owner frame on the UI thread.
        let dpi = unsafe { GetDpiForWindow(frame) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
        }
    }
}

struct SubclassState {
    min_width_dip: Cell<f32>,
    min_height_dip: Cell<f32>,
    visible: Rc<Cell<bool>>,
    on_close: RefCell<Option<Box<dyn Fn()>>>,
}

thread_local! {
    // Entries are removed in `Drop` and `WM_NCDESTROY`; never let TLS teardown
    // drop closures while Windows holds the loader lock.
    static TOOL_SUBCLASSES: RefCell<ManuallyDrop<HashMap<isize, Rc<SubclassState>>>> =
        RefCell::new(ManuallyDrop::new(HashMap::new()));
}

/// Owned handle keeping a top-level tool window's Win32 owner, subclass, and
/// [`SurfaceRegistration`] alive.
///
/// Dropping this handle detaches the subclass and unregisters from
/// [`InputState`]. Call [`Self::hide`] before teardown so the frame's hover
/// state refreshes cleanly.
pub(crate) struct ToolWindowHandle {
    hwnd: HWND,
    input: Rc<InputState>,
    visible: Rc<Cell<bool>>,
    dark_applied: Cell<Option<bool>>,
    _registration: Option<SurfaceRegistration>,
}

impl ToolWindowHandle {
    /// Configures `hwnd` as a top-level tool window owned by `frame`, applies
    /// DPI-scaled size and titlebar theme, installs the min-size/close subclass,
    /// and registers it with `input`.
    ///
    /// `on_close` runs when the user clicks the titlebar close button (Alt+F4 /
    /// `WM_CLOSE`). The native window is **not** destroyed; the callback should
    /// hide and notify the browser to dismiss the matching tool state.
    pub(crate) fn attach(
        hwnd: HWND,
        frame: HWND,
        input: &Rc<InputState>,
        config: ToolWindowConfig,
        on_close: Box<dyn Fn()>,
    ) -> io::Result<Self> {
        let key = hwnd.0.addr().cast_signed();
        // Clear any stale error before `SetWindowLongPtrW`, matching
        // `browser_tools_window.cpp:73-76`.
        // SAFETY: Clears the thread's last-error slot on this UI thread.
        unsafe { SetLastError(windows::Win32::Foundation::NO_ERROR) };
        // SAFETY: Setting `GWLP_HWNDPARENT` on a top-level window owned by this UI thread.
        let prev =
            unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, frame.0.addr().cast_signed()) };
        if prev == 0 {
            // SAFETY: Reads the thread error produced by the preceding `SetWindowLongPtrW`.
            let last_err = unsafe { windows::Win32::Foundation::GetLastError() };
            if last_err.is_err() {
                return Err(io::Error::last_os_error());
            }
        }

        let scale = ToolWindowConfig::scale_for(frame);
        let width_px = scale_dip(config.width_dip, scale).max(1);
        let height_px = scale_dip(config.height_dip, scale).max(1);
        // SAFETY: Resizes the newly created tool window hidden without activating it.
        let _resized = unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                width_px,
                height_px,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };

        let visible = Rc::new(Cell::new(false));
        let state = Rc::new(SubclassState {
            min_width_dip: Cell::new(config.min_width_dip),
            min_height_dip: Cell::new(config.min_height_dip),
            visible: Rc::clone(&visible),
            on_close: RefCell::new(Some(on_close)),
        });
        TOOL_SUBCLASSES.with_borrow_mut(|map| {
            map.insert(key, Rc::clone(&state));
        });
        // SAFETY: Installs a UI-thread subclass removed in `Drop` or `WM_NCDESTROY`.
        let installed =
            unsafe { SetWindowSubclass(hwnd, Some(tool_window_proc), TOOL_WINDOW_SUBCLASS_ID, 0) };
        if !installed.as_bool() {
            TOOL_SUBCLASSES.with_borrow_mut(|map| {
                map.remove(&key);
            });
            return Err(io::Error::other("SetWindowSubclass failed for tool window"));
        }

        let registration = SurfaceRegistration::new(hwnd, input, SurfaceKind::Chrome).ok();
        let handle = Self {
            hwnd,
            input: Rc::clone(input),
            visible,
            dark_applied: Cell::new(None),
            _registration: registration,
        };
        handle.set_titlebar_theme(config.dark, config.high_contrast);
        Ok(handle)
    }

    /// Underlying Win32 window handle.
    #[must_use]
    pub(crate) const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Updates the DWM titlebar appearance without overriding high contrast
    /// (`browser_tools_window.cpp:612-620`).
    pub(crate) fn set_titlebar_theme(&self, dark: bool, high_contrast: bool) {
        if let Some((hwnd, dark)) = self.prepare_titlebar_theme(dark, high_contrast) {
            apply_tool_titlebar_theme(hwnd, dark);
        }
    }

    pub(crate) fn prepare_titlebar_theme(
        &self,
        dark: bool,
        high_contrast: bool,
    ) -> Option<(HWND, bool)> {
        let dark = dark && !high_contrast;
        (self.dark_applied.replace(Some(dark)) != Some(dark)).then_some((self.hwnd, dark))
    }

    /// Shows and activates the tool window on the UI thread.
    pub(crate) fn show_and_activate(&self) {
        self.visible.set(true);
        // SAFETY: Valid owned window on the calling UI thread.
        let _was = unsafe { ShowWindow(self.hwnd, SW_SHOW) };
        // SAFETY: Valid owned window on the calling UI thread.
        let _fg = unsafe { SetForegroundWindow(self.hwnd) };
    }

    /// Hides the tool window without destroying it and queues a hover refresh
    /// on the owning frame (`browser_tools_window.cpp:276-286`).
    ///
    /// Does **not** close dropdown popups from an inactive hide path.
    pub(crate) fn hide(&self) {
        if !self.visible.replace(false) {
            return;
        }
        // SAFETY: Valid owned window on the calling UI thread.
        if unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            // SAFETY: `IsWindow` just confirmed the handle is valid on this UI thread.
            let _was = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        self.input.queue_hover_refresh();
    }
}

pub(crate) fn apply_tool_titlebar_theme(hwnd: HWND, dark: bool) {
    let value = BOOL::from(dark);
    let value_size = u32::try_from(size_of::<BOOL>()).unwrap_or(4);
    // SAFETY: The caller passes the live owned tool HWND and a stack BOOL for the call.
    let _result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&value).cast(),
            value_size,
        )
    };
}

impl Drop for ToolWindowHandle {
    fn drop(&mut self) {
        let key = self.hwnd.0.addr().cast_signed();
        TOOL_SUBCLASSES.with_borrow_mut(|map| {
            map.remove(&key);
        });
        // SAFETY: Checks whether the handle is still valid before removing the subclass.
        if unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            // SAFETY: Removes our own subclass from a live HWND on this UI thread.
            let _removed = unsafe {
                RemoveWindowSubclass(self.hwnd, Some(tool_window_proc), TOOL_WINDOW_SUBCLASS_ID)
            };
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "DIP sizes scaled by desktop DPI fit i32 pixels"
)]
fn scale_dip(value: f32, scale: f32) -> i32 {
    if !value.is_finite() || value <= 0.0 || !scale.is_finite() || scale <= 0.0 {
        return 0;
    }
    (value * scale).round() as i32
}

unsafe extern "system" fn tool_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let key = hwnd.0.addr().cast_signed();
    match message {
        WM_GETMINMAXINFO => {
            let state = TOOL_SUBCLASSES.with_borrow(|map| map.get(&key).cloned());
            if let Some(state) = state {
                // SAFETY: DefSubclassProc populates default limits before we raise the minimum.
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                let info = lparam.0 as *mut MINMAXINFO;
                if !info.is_null() {
                    let scale = ToolWindowConfig::scale_for(hwnd);
                    let min_w = scale_dip(state.min_width_dip.get(), scale);
                    let min_h = scale_dip(state.min_height_dip.get(), scale);
                    // SAFETY: `WM_GETMINMAXINFO` supplies a writable `MINMAXINFO`.
                    let min_track = unsafe { &mut (*info).ptMinTrackSize };
                    if min_w > 0 {
                        min_track.x = min_track.x.max(min_w);
                    }
                    if min_h > 0 {
                        min_track.y = min_track.y.max(min_h);
                    }
                }
                return result;
            }
        }
        WM_CLOSE => {
            let state = TOOL_SUBCLASSES.with_borrow(|map| map.get(&key).cloned());
            if let Some(state) = state {
                // Cancel native destruction and let the owner hide + notify the browser.
                if let Some(on_close) = state.on_close.borrow().as_ref() {
                    on_close();
                }
                return LRESULT(0);
            }
        }
        WM_NCDESTROY => {
            TOOL_SUBCLASSES.with_borrow_mut(|map| {
                if let Some(state) = map.remove(&key) {
                    state.visible.set(false);
                    *state.on_close.borrow_mut() = None;
                }
            });
            // SAFETY: Removes our own subclass before final destruction.
            let _removed = unsafe {
                RemoveWindowSubclass(hwnd, Some(tool_window_proc), TOOL_WINDOW_SUBCLASS_ID)
            };
        }
        _ => {}
    }
    // SAFETY: Forwards unhandled messages down the subclass chain.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

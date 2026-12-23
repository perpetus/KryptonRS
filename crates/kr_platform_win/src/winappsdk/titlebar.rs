//! WinAppSDK `AppWindow`, `AppWindowTitleBar`, and
//! `InputNonClientPointerSource` wrapper for embedded browser frames.
//!
//! All WinRT objects live strictly on the calling UI thread inside
//! [`NativeTitleBarBackend`], never in static or thread-local storage.

use std::ffi::c_void;
use std::sync::Arc;

use gpui::App;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
use windows_core::EventRevoker;

use super::runtime;
use super::titlebar_bindings::{
    AppWindow, AppWindowTitleBar, Color, IconShowOptions, InputNonClientPointerSource,
    NonClientRegionKind as NativeRegionKind, RectInt32, TitleBarHeightOption, WindowId,
};

/// Non-client pointer region kind managed via `InputNonClientPointerSource`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionRegionKind {
    Passthrough,
    Caption,
    Minimize,
    Maximize,
    Close,
}

impl CaptionRegionKind {
    const fn to_native(self) -> NativeRegionKind {
        match self {
            Self::Passthrough => NativeRegionKind::Passthrough,
            Self::Caption => NativeRegionKind::Caption,
            Self::Minimize => NativeRegionKind::Minimize,
            Self::Maximize => NativeRegionKind::Maximize,
            Self::Close => NativeRegionKind::Close,
        }
    }
}

/// Physical pixel rectangle for `InputNonClientPointerSource` regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionRectPx {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// Measured standard caption extents in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawTitleBarMetrics {
    pub height_px: i32,
    pub left_inset_px: i32,
    pub right_inset_px: i32,
}

/// `Windows.UI.Color` channels for `AppWindowTitleBar` caption buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptionColorRgba {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl CaptionColorRgba {
    const fn to_native(self) -> Color {
        Color {
            A: self.a,
            R: self.r,
            G: self.g,
            B: self.b,
        }
    }
}

/// Incremental caption button colour updates matching `NativeTitleBar::ApplyTheme`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptionButtonColorUpdate {
    pub background: Option<CaptionColorRgba>,
    pub foreground: Option<CaptionColorRgba>,
    pub hover_background: Option<CaptionColorRgba>,
    pub pressed_background: Option<CaptionColorRgba>,
}

/// Events forwarded from `AppWindow` and `InputNonClientPointerSource`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleBarEvent {
    WindowChanged {
        presenter: bool,
        size: bool,
        visibility: bool,
    },
    PointerChanged,
    MoveSizeChanged(bool),
}

/// Owns the WinRT `AppWindow`, `AppWindowTitleBar`, `InputNonClientPointerSource`,
/// and explicit `EventRevoker` subscriptions for one host frame HWND.
pub struct NativeTitleBarBackend {
    hwnd: isize,
    window: AppWindow,
    bar: AppWindowTitleBar,
    input: InputNonClientPointerSource,
    previous_extended: bool,
    previous_height: TitleBarHeightOption,
    previous_icon: IconShowOptions,
    revokers: Vec<EventRevoker>,
    closed: bool,
}

impl NativeTitleBarBackend {
    /// Initializes WinAppSDK titlebar customization on `parent_hwnd`.
    pub fn open(
        parent_hwnd: isize,
        on_event: Arc<dyn Fn(TitleBarEvent) + Send + Sync>,
        cx: &mut App,
    ) -> Result<Self, String> {
        if !runtime::ensure_titlebar_runtime(cx) {
            return Err("WinAppSDK titlebar runtime unavailable".to_owned());
        }
        let supported = AppWindowTitleBar::IsCustomizationSupported()
            .map_err(|err| format!("IsCustomizationSupported failed: {err}"))?;
        if !supported {
            return Err("Native title bar customization is unsupported".to_owned());
        }

        let window_id = WindowId {
            Value: parent_hwnd.cast_unsigned() as u64,
        };
        let window = AppWindow::GetFromWindowId(window_id)
            .map_err(|err| format!("AppWindow::GetFromWindowId failed: {err}"))?;
        let bar = window
            .TitleBar()
            .map_err(|err| format!("AppWindow::TitleBar failed: {err}"))?;
        let previous_extended = bar
            .ExtendsContentIntoTitleBar()
            .map_err(|err| format!("ExtendsContentIntoTitleBar failed: {err}"))?;
        let previous_height = bar
            .PreferredHeightOption()
            .map_err(|err| format!("PreferredHeightOption failed: {err}"))?;
        let previous_icon = bar
            .IconShowOptions()
            .map_err(|err| format!("IconShowOptions failed: {err}"))?;

        let configure = || -> windows_core::Result<InputNonClientPointerSource> {
            if !previous_extended {
                bar.SetExtendsContentIntoTitleBar(true)?;
            }
            if bar.PreferredHeightOption()? != TitleBarHeightOption::Standard {
                bar.SetPreferredHeightOption(TitleBarHeightOption::Standard)?;
            }
            if !previous_extended || previous_icon != IconShowOptions::HideIconAndSystemMenu {
                bar.SetIconShowOptions(IconShowOptions::HideIconAndSystemMenu)?;
            }
            InputNonClientPointerSource::GetForWindowId(window_id)
        };
        let input = configure().map_err(|err| {
            restore_titlebar(&bar, previous_extended, previous_height, previous_icon);
            format!("Could not configure AppWindowTitleBar or get its input source: {err}")
        })?;

        let mut revokers = Vec::with_capacity(8);
        let changed_cb = Arc::clone(&on_event);
        let changed = window
            .Changed(move |_, args| {
                let Some(args) = args.as_ref() else {
                    return;
                };
                let presenter = args.DidPresenterChange().unwrap_or(false);
                let size = args.DidSizeChange().unwrap_or(false);
                let visibility = args.DidVisibilityChange().unwrap_or(false);
                changed_cb(TitleBarEvent::WindowChanged {
                    presenter,
                    size,
                    visibility,
                });
            })
            .map_err(|err| {
                restore_titlebar(&bar, previous_extended, previous_height, previous_icon);
                format!("AppWindow::Changed subscription failed: {err}")
            })?;
        revokers.push(changed);

        // Pointer and move/size events are best-effort (`native_titlebar.cpp:374-377`).
        let pointer_cb = Arc::clone(&on_event);
        if let Ok(token) = input.PointerEntered(move |_, _| {
            pointer_cb(TitleBarEvent::PointerChanged);
        }) {
            revokers.push(token);
        }
        let pointer_cb = Arc::clone(&on_event);
        if let Ok(token) = input.PointerExited(move |_, _| {
            pointer_cb(TitleBarEvent::PointerChanged);
        }) {
            revokers.push(token);
        }
        let pointer_cb = Arc::clone(&on_event);
        if let Ok(token) = input.PointerMoved(move |_, _| {
            pointer_cb(TitleBarEvent::PointerChanged);
        }) {
            revokers.push(token);
        }
        let pointer_cb = Arc::clone(&on_event);
        if let Ok(token) = input.PointerPressed(move |_, _| {
            pointer_cb(TitleBarEvent::PointerChanged);
        }) {
            revokers.push(token);
        }
        let pointer_cb = Arc::clone(&on_event);
        if let Ok(token) = input.PointerReleased(move |_, _| {
            pointer_cb(TitleBarEvent::PointerChanged);
        }) {
            revokers.push(token);
        }
        let move_enter_cb = Arc::clone(&on_event);
        if let Ok(token) = input.EnteredMoveSize(move |_, _| {
            move_enter_cb(TitleBarEvent::MoveSizeChanged(true));
        }) {
            revokers.push(token);
        }
        if let Ok(token) = input.ExitedMoveSize(move |_, _| {
            on_event(TitleBarEvent::MoveSizeChanged(false));
        }) {
            revokers.push(token);
        }

        Ok(Self {
            hwnd: parent_hwnd,
            window,
            bar,
            input,
            previous_extended,
            previous_height,
            previous_icon,
            revokers,
            closed: false,
        })
    }

    /// Reads standard height and insets when not collapsed (`native_titlebar.cpp:280-289`).
    #[must_use]
    pub fn raw_standard_metrics(&self) -> Option<RawTitleBarMetrics> {
        if self.closed {
            return None;
        }
        if self.bar.PreferredHeightOption().ok() == Some(TitleBarHeightOption::Collapsed) {
            return None;
        }
        let height_px = self.bar.Height().ok()?;
        let left_inset_px = self.bar.LeftInset().ok()?;
        let right_inset_px = self.bar.RightInset().ok()?;
        Some(RawTitleBarMetrics {
            height_px,
            left_inset_px,
            right_inset_px,
        })
    }

    /// Current client width in physical pixels (`window_.ClientSize().Width`).
    #[must_use]
    pub fn client_width_px(&self) -> i32 {
        if self.closed {
            return 0;
        }
        self.window.ClientSize().map_or(0, |size| size.Width)
    }

    /// Shows (`Standard`) or hides (`Collapsed`) the native caption controls.
    pub fn set_caption_visible(&self, visible: bool) -> Result<bool, String> {
        if self.closed {
            return Ok(false);
        }
        let target = if visible {
            TitleBarHeightOption::Standard
        } else {
            TitleBarHeightOption::Collapsed
        };
        let extended = self.bar.ExtendsContentIntoTitleBar().unwrap_or(false);
        if !extended {
            self.bar
                .SetExtendsContentIntoTitleBar(true)
                .map_err(|err| format!("ExtendsContentIntoTitleBar(true) failed: {err}"))?;
        }
        let height_changed = self.bar.PreferredHeightOption().ok() != Some(target);
        if height_changed {
            self.bar
                .SetPreferredHeightOption(target)
                .map_err(|err| format!("PreferredHeightOption failed: {err}"))?;
        }
        Ok(!extended || height_changed)
    }

    /// Clears custom caption button colours so High Contrast uses system defaults.
    pub fn clear_button_colors(&self) {
        if self.closed {
            return;
        }
        drop(self.bar.SetButtonBackgroundColor(None));
        drop(self.bar.SetButtonInactiveBackgroundColor(None));
        drop(self.bar.SetButtonForegroundColor(None));
        drop(self.bar.SetButtonInactiveForegroundColor(None));
        drop(self.bar.SetButtonHoverBackgroundColor(None));
        drop(self.bar.SetButtonHoverForegroundColor(None));
        drop(self.bar.SetButtonPressedBackgroundColor(None));
        drop(self.bar.SetButtonPressedForegroundColor(None));
    }

    /// Applies updated non-high-contrast caption button colours.
    pub fn apply_button_colors(&self, update: CaptionButtonColorUpdate) {
        if self.closed {
            return;
        }
        // Windows redraws the caption buttons after every colour. Collapsing
        // them first leaves one redraw, but would blink in a visible window.
        // SAFETY: Read-only query; a destroyed handle only reports hidden.
        let visible = unsafe { IsWindowVisible(HWND(self.hwnd as *mut c_void)) }.as_bool();
        let collapsed = !visible
            && self.bar.PreferredHeightOption().ok() == Some(TitleBarHeightOption::Standard)
            && self
                .bar
                .SetPreferredHeightOption(TitleBarHeightOption::Collapsed)
                .is_ok();
        if let Some(bg) = update.background.map(CaptionColorRgba::to_native) {
            drop(self.bar.SetButtonBackgroundColor(Some(bg)));
            drop(self.bar.SetButtonInactiveBackgroundColor(Some(bg)));
        }
        if let Some(fg) = update.foreground.map(CaptionColorRgba::to_native) {
            drop(self.bar.SetButtonForegroundColor(Some(fg)));
            drop(self.bar.SetButtonInactiveForegroundColor(Some(fg)));
            drop(self.bar.SetButtonHoverForegroundColor(Some(fg)));
            drop(self.bar.SetButtonPressedForegroundColor(Some(fg)));
        }
        if let Some(hover) = update.hover_background.map(CaptionColorRgba::to_native) {
            drop(self.bar.SetButtonHoverBackgroundColor(Some(hover)));
        }
        if let Some(pressed) = update.pressed_background.map(CaptionColorRgba::to_native) {
            drop(self.bar.SetButtonPressedBackgroundColor(Some(pressed)));
        }
        if collapsed {
            drop(
                self.bar
                    .SetPreferredHeightOption(TitleBarHeightOption::Standard),
            );
        }
    }

    /// Updates one `InputNonClientPointerSource` region when changed or when SDK reset it.
    pub fn sync_region(
        &self,
        kind: CaptionRegionKind,
        rects: &[RegionRectPx],
        verify: bool,
        applied: &mut Vec<RegionRectPx>,
    ) -> bool {
        if self.closed {
            return false;
        }
        let native_kind = kind.to_native();
        if applied.as_slice() == rects {
            if !verify || applied.is_empty() {
                return false;
            }
            if let Ok(current) = self.input.GetRegionRects(native_kind)
                && current.len() == applied.len()
                && current.iter().zip(applied.iter()).all(|(a, b)| {
                    a.X == b.left && a.Y == b.top && a.Width == b.width && a.Height == b.height
                })
            {
                return false;
            }
        }
        let result = if rects.is_empty() {
            self.input.ClearRegionRects(native_kind)
        } else {
            let native_rects: Vec<RectInt32> = rects
                .iter()
                .map(|r| RectInt32 {
                    X: r.left,
                    Y: r.top,
                    Width: r.width,
                    Height: r.height,
                })
                .collect();
            self.input.SetRegionRects(native_kind, &native_rects)
        };
        if result.is_err() {
            return false;
        }
        applied.clear();
        applied.extend_from_slice(rects);
        true
    }

    /// Revokes event tokens and restores host window titlebar state before teardown.
    pub fn close(&mut self, had_caption: bool, had_passthrough: bool, had_buttons: [bool; 3]) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.revokers.clear();

        let hwnd = HWND(self.hwnd as *mut c_void);
        // SAFETY: `IsWindow` queries whether the host frame HWND is still live on this thread.
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            if had_passthrough {
                drop(self.input.ClearRegionRects(NativeRegionKind::Passthrough));
            }
            if had_caption {
                drop(self.input.ClearRegionRects(NativeRegionKind::Caption));
            }
            let button_kinds = [
                NativeRegionKind::Minimize,
                NativeRegionKind::Maximize,
                NativeRegionKind::Close,
            ];
            for (kind, active) in button_kinds.into_iter().zip(had_buttons) {
                if active {
                    drop(self.input.ClearRegionRects(kind));
                }
            }
            restore_titlebar(
                &self.bar,
                self.previous_extended,
                self.previous_height,
                self.previous_icon,
            );
        }
    }
}

impl Drop for NativeTitleBarBackend {
    fn drop(&mut self) {
        self.close(false, false, [false; 3]);
    }
}

fn restore_titlebar(
    bar: &AppWindowTitleBar,
    extended: bool,
    height: TitleBarHeightOption,
    icon: IconShowOptions,
) {
    drop(bar.SetIconShowOptions(icon));
    drop(bar.SetPreferredHeightOption(height));
    drop(bar.SetExtendsContentIntoTitleBar(extended));
}

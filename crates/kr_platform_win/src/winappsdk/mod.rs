//! Windows App SDK 2.7.0 system backdrops (`DesktopAcrylicController`,
//! `MicaController`) hosted on a bottom-most `Windows.UI.Composition`
//! `DesktopWindowTarget` (`isTopmost = false`) with `RectangleClip`, underneath
//! GPUI's topmost DirectComposition target (`topmost = true`) â€” zero XAML and
//! zero child HWND.

#[cfg(windows)]
pub(crate) mod bindings;
#[cfg(windows)]
mod titlebar;
#[cfg(windows)]
pub(crate) mod titlebar_bindings;
#[cfg(all(windows, feature = "backdrop-spike"))]
pub(crate) mod xaml_bindings;

#[cfg(windows)]
mod backdrop;
#[cfg(windows)]
mod backdrop_motion;
#[cfg(windows)]
mod popup_glass;
#[cfg(windows)]
mod runtime;

#[cfg(windows)]
pub use titlebar::{
    CaptionButtonColorUpdate, CaptionColorRgba, CaptionRegionKind, NativeTitleBarBackend,
    RawTitleBarMetrics, RegionRectPx, TitleBarEvent,
};
#[cfg(windows)]
pub fn register_titlebar_cleanup(cleanup: Box<dyn FnOnce()>, cx: &mut App) {
    runtime::register_titlebar_cleanup(cleanup, cx);
}

use gpui::{App, Window};

/// System backdrop material requested for a transient popup surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackdropMaterial {
    /// No WinAppSDK backdrop; GPUI draws a solid surface.
    #[default]
    Solid,
    /// Windows 11 Desktop Acrylic (`DesktopAcrylicKind::Base`).
    AcrylicBase,
    /// Windows 11 Desktop Acrylic (`DesktopAcrylicKind::Thin`).
    AcrylicThin,
    /// Windows 11 Mica (`MicaKind::Base`).
    MicaBase,
    /// Windows 11 Mica Alt (`MicaKind::BaseAlt`).
    MicaAlt,
}

impl BackdropMaterial {
    /// Returns whether this material requires loading the Windows App SDK runtime.
    #[must_use]
    pub const fn uses_winappsdk(self) -> bool {
        !matches!(self, Self::Solid)
    }
}

/// Optional custom Acrylic frost opacities and theme-specific ARGB tint/fallback
/// colours, matching `Frost` in KryptonUI's `menu_material.cpp:30-33`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropFrost {
    pub tint_opacity: f32,
    pub luminosity_opacity: f32,
    /// Packed `0xAARRGGBB` tint & fallback for light mode; `None` keeps system tint.
    pub light_argb: Option<u32>,
    /// Packed `0xAARRGGBB` tint & fallback for dark mode; `None` keeps system tint.
    pub dark_argb: Option<u32>,
}

/// A colour of the window's own over the system material, in place of the
/// material's default tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackdropTint {
    /// Packed `0xAARRGGBB`. Its alpha is the tint's opacity, and none at all
    /// leaves the material as the system has it.
    pub argb: u32,
    /// Packed opaque colour for when the system can't draw the material.
    pub fallback_argb: u32,
}

/// Content rectangle inside an expanded popup HWND in physical pixels.
///
/// Matches WinUI's windowed-popup layout where the HWND is expanded by shadow
/// margins (`(10, 2, 10, 18)` DIP for menus) and the system backdrop is clipped
/// strictly to the rounded content rectangle inside those margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupContentRect {
    pub x_px: i32,
    pub y_px: i32,
    pub width_px: i32,
    pub height_px: i32,
}

/// Configuration for a popup window's system backdrop and rounded content clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupBackdropConfig {
    pub material: BackdropMaterial,
    pub frost: Option<BackdropFrost>,
    pub tint: Option<BackdropTint>,
    /// Target content corner radius in DIPs (already resolved for `CornerStyle`).
    pub corner_radius_dip: f32,
    /// Uniform border thickness in DIPs (`1.0` for menus); the backdrop clip is
    /// inset by this amount and its corner radius reduced by half, matching
    /// WinUI's `CPopup::ApplyRootRoundedCornerClipToSystemBackdrop`
    /// (`Popup.cpp:1970-1982`).
    pub border_thickness_dip: f32,
    /// The glass to draw over the material while the theme asks for live glass.
    #[cfg(windows)]
    pub glass: Option<crate::glass::GlassPreset>,
}

impl Default for PopupBackdropConfig {
    fn default() -> Self {
        Self {
            material: BackdropMaterial::AcrylicBase,
            frost: None,
            tint: None,
            corner_radius_dip: 8.0,
            border_thickness_dip: 1.0,
            #[cfg(windows)]
            glass: None,
        }
    }
}

/// Owned handle to a popup window's attached WinAppSDK backdrop surface.
///
/// Closing or dropping this handle detaches the controller and tears down the
/// `DesktopWindowTarget` and `SpriteVisual`. After `cx.on_app_quit` has run,
/// `Drop` is a guaranteed no-op.
pub struct BackdropSurface {
    #[cfg(windows)]
    inner: Option<backdrop::BackdropSurfaceHandle>,
}

impl BackdropSurface {
    /// Lends the active clipped material to a visual-only popup window.
    pub fn attach_popup_exit(
        &self,
        hwnd: isize,
    ) -> gpui::Result<Option<Box<dyn gpui::PopupExitBackdrop>>> {
        #[cfg(windows)]
        if let Some(inner) = self.inner.as_ref() {
            return Ok(inner.attach_exit(hwnd)?);
        }
        #[cfg(not(windows))]
        let _ = hwnd;
        Ok(None)
    }

    /// Starts the native portion of an anchored popup entrance.
    #[must_use]
    pub fn play_anchor_entrance(&self, motion: kr_ui::tokens::motion::PopupEntranceMotion) -> bool {
        #[cfg(windows)]
        if let Some(target) = self
            .inner
            .as_ref()
            .and_then(backdrop::BackdropSurfaceHandle::motion_target)
        {
            return match target.play(motion) {
                Ok(()) => true,
                Err(error) => {
                    static LOGGED: std::sync::Once = std::sync::Once::new();
                    LOGGED.call_once(|| {
                        log::warn!(
                            "winappsdk: popup backdrop entrance uses a static brush: {error}"
                        );
                    });
                    drop(target.stop());
                    false
                }
            };
        }
        #[cfg(not(windows))]
        let _ = motion;
        false
    }

    /// Restores native material placement before an owned popup is hidden.
    pub fn stop_anchor_entrance(&self) {
        #[cfg(windows)]
        if let Some(target) = self
            .inner
            .as_ref()
            .and_then(backdrop::BackdropSurfaceHandle::motion_target)
        {
            drop(target.stop());
        }
    }

    /// Moves the material as `motion` moves the window's own surfaces. Whether
    /// it does, and won't stay in its place instead.
    #[must_use]
    pub fn play_slide(&self, motion: &gpui::CompositorMotion<'_>) -> bool {
        #[cfg(windows)]
        if let Some(target) = self
            .inner
            .as_ref()
            .and_then(backdrop::BackdropSurfaceHandle::motion_target)
        {
            return match target.slide(motion) {
                Ok(()) => true,
                Err(error) => {
                    static LOGGED: std::sync::Once = std::sync::Once::new();
                    LOGGED.call_once(|| {
                        log::warn!("winappsdk: a backdrop does not follow its slide: {error}");
                    });
                    drop(target.rest());
                    false
                }
            };
        }
        #[cfg(not(windows))]
        let _ = motion;
        false
    }

    /// Puts the material back in its place after a slide.
    pub fn stop_slide(&self) {
        #[cfg(windows)]
        if let Some(target) = self
            .inner
            .as_ref()
            .and_then(backdrop::BackdropSurfaceHandle::motion_target)
        {
            drop(target.rest());
        }
    }

    /// Sets how much of the material shows, whether or not its brush has
    /// arrived.
    pub fn set_opacity(&self, opacity: f32) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.as_ref() {
            inner.set_opacity(opacity);
        }
        #[cfg(not(windows))]
        let _ = opacity;
    }

    /// Returns whether a live WinAppSDK Acrylic or Mica controller is currently
    /// painting behind this popup (i.e. not Solid, not High Contrast, and
    /// runtime available).
    #[must_use]
    pub fn is_backdrop_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.inner
                .as_ref()
                .is_some_and(backdrop::BackdropSurfaceHandle::is_backdrop_active)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Returns whether the popup card background should stay transparent so the
    /// WinAppSDK backdrop (or pending brush) shows cleanly without flashing the
    /// Solid `#1F1F1F` fallback token, matching WinUI / KryptonUI
    /// (`native_theme.cpp:126-131`, `popup-system-backdrop.md:100-116`).
    #[must_use]
    pub fn expects_backdrop(&self, cx: &App) -> bool {
        #[cfg(windows)]
        {
            self.inner
                .as_ref()
                .is_some_and(|inner| inner.expects_backdrop(cx))
        }
        #[cfg(not(windows))]
        {
            let _ = cx;
            false
        }
    }

    /// Updates the clipped backdrop content rectangle inside the popup HWND in
    /// the same frame as a popup resize or DPI change.
    pub fn set_content_rect(&self, rect: PopupContentRect, scale_factor: f32) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.as_ref() {
            inner.set_content_rect(rect, scale_factor);
        }
        #[cfg(not(windows))]
        let _ = (rect, scale_factor);
    }

    /// Updates the popup's material, frost, corner radius, or border inset live.
    pub fn set_config(&self, config: PopupBackdropConfig, cx: &mut App) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.as_ref() {
            inner.set_config(config, cx);
        }
        #[cfg(not(windows))]
        let _ = (config, cx);
    }

    /// Explicitly detaches and closes this backdrop surface now.
    pub fn close(&mut self) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.take() {
            inner.close();
        }
    }

    /// Registers a UI-thread callback invoked whenever this surface's active
    /// backdrop state changes asynchronously (for example when WinAppSDK
    /// delivers its `CompositionBrush` after first render).
    pub fn set_on_change(&self, callback: impl Fn(&mut App) + 'static) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.as_ref() {
            inner.set_on_change(callback);
        }
        #[cfg(not(windows))]
        drop(callback);
    }

    /// Elapsed milliseconds from `since` until the WinAppSDK brush was applied
    /// on this popup's visual, or `None` if no brush has been applied yet.
    #[must_use]
    pub fn brush_applied_elapsed_from(&self, since: std::time::Instant) -> Option<f64> {
        #[cfg(windows)]
        {
            self.inner
                .as_ref()
                .and_then(|inner| inner.brush_applied_elapsed_from(since))
        }
        #[cfg(not(windows))]
        {
            let _ = since;
            None
        }
    }
}

impl Drop for BackdropSurface {
    fn drop(&mut self) {
        self.close();
    }
}

/// Prepares the system dispatcher for compositor effects on the
/// current UI STA, before a native caption or chrome window is opened.
#[cfg(windows)]
pub fn prepare_system_composition(cx: &mut App) {
    runtime::prepare_system_composition(cx);
}

/// Starts apartment-independent preparation before a shell is created.
#[cfg(windows)]
pub fn prepare_launch() {
    let _started = runtime::start_bootstrap();
}

/// Joins launch preparation during explicit shutdown, outside the loader lock.
#[cfg(windows)]
pub fn join_launch() {
    runtime::join_bootstrap();
}

/// Schedules dedicated-thread COM-initialized `MddBootstrapInitialize2` +
/// UI-thread idle `Compositor` warm-up when `material` is non-Solid and High
/// Contrast is off.
///
/// Call this **after** the first main-window frame presents (e.g. from
/// `window.on_next_frame`) so cold launch pays zero WinAppSDK cost while the
/// first menu open hits the warm path.
pub fn warm_up_if_needed(material: BackdropMaterial, cx: &mut App) {
    #[cfg(windows)]
    runtime::warm_up_if_needed(material, cx);
    #[cfg(not(windows))]
    let _ = (material, cx);
}

/// Attaches a WinAppSDK backdrop (clipped to `content_rect` with rounded
/// corners) and sets `DWMWCP_DONOTROUND` + `DWMNCRP_DISABLED` on a GPUI popup
/// window opened with `topmost_direct_composition: true` and
/// `WindowBackgroundAppearance::Transparent`. A child window has no corners or
/// border to set.
pub fn attach_popup_backdrop(
    window: &Window,
    content_rect: PopupContentRect,
    config: PopupBackdropConfig,
    cx: &mut App,
) -> BackdropSurface {
    #[cfg(windows)]
    {
        BackdropSurface {
            inner: backdrop::attach(window, content_rect, config, cx),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, content_rect, config, cx);
        BackdropSurface {}
    }
}

/// Returns whether `Microsoft.UI.Xaml.dll` is loaded in the current process
/// (used for spike diagnostics to verify zero-XAML operation).
#[must_use]
pub fn is_xaml_dll_loaded() -> bool {
    #[cfg(windows)]
    {
        runtime::is_xaml_dll_loaded()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The directory holding this binary (`ui.dll` when embedded), where
/// its runtime files such as `fonts/` sit.
#[cfg(windows)]
#[must_use]
pub fn module_directory() -> Option<std::path::PathBuf> {
    runtime::runtime_directory()
}

/// Pushes live light/dark and high-contrast changes to every currently open
/// popup backdrop surface.
#[cfg(windows)]
pub fn sync_open_backdrops(cx: &mut App) {
    runtime::sync_open_backdrops(None, cx);
}

/// Updates only backdrop surfaces owned by this window context.
#[cfg(windows)]
pub fn sync_window_backdrops(owner: gpui::EntityId, cx: &mut App) {
    runtime::sync_open_backdrops(Some(owner), cx);
}

/// Detaches controllers on failed surfaces (or all surfaces after a session
/// fallback) and refreshes open windows once a backdrop brush attaches or clears.
#[cfg(windows)]
pub(crate) fn handle_backdrop_state_change(cx: &mut App) {
    runtime::handle_backdrop_state_change(cx);
}

//! Windows-only platform edge integrations for KryptonRS.
//!
//! Keeps `kr_ui` platform-free by reading Windows accessibility, accent colour,
//! motion settings, and WinAppSDK system backdrops here and pushing updates into
//! `kr_ui`'s theme global.

#![cfg_attr(windows, expect(unsafe_code, reason = "Win32 and WinRT FFI"))]

#[cfg(windows)]
mod address_composition;
#[cfg(windows)]
mod backdrop_composition;
#[cfg(windows)]
mod clipboard_link;
#[cfg(windows)]
mod composition_bitmap;
#[cfg(windows)]
mod date_text;
#[cfg(windows)]
mod energy_saver;
#[cfg(windows)]
pub mod glass;
#[cfg(windows)]
mod interface_fonts;
mod library_calendar;
#[cfg(windows)]
mod page_share;
#[cfg(windows)]
mod spell_check;
#[cfg(windows)]
mod sprite_composition;
#[cfg(windows)]
mod system_theme;
#[cfg(windows)]
mod voice_glow;
pub mod winappsdk;

#[cfg(windows)]
pub use clipboard_link::new_clipboard_link;
#[cfg(windows)]
pub use interface_fonts::{InterfaceFont, installed_interface_fonts};
pub use library_calendar::WindowsLibraryCalendar;
#[cfg(windows)]
pub use page_share::PageShare;
#[cfg(windows)]
pub use spell_check::WindowsSpellChecker;

#[cfg(windows)]
pub use system_theme::SystemThemeMode;

use gpui::App;

/// Controls how Windows system theme broadcasts update `kr_ui`'s light/dark appearance.
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemThemeMode {
    #[default]
    FollowSystemAppearance,
    HostOwnsAppearance,
}

/// Reads initial Windows high-contrast, accent, and animation settings and
/// installs event-driven listeners (`UISettings::ColorValuesChanged`,
/// `UISettings::AnimationsEnabledChanged`, and `WM_SETTINGCHANGE`), deriving
/// light/dark appearance from Windows (`FollowSystemAppearance`).
///
/// No-op on non-Windows platforms.
pub fn init_system_theme(cx: &mut App) {
    init_system_theme_with_mode(SystemThemeMode::FollowSystemAppearance, cx);
}

/// Same as [`init_system_theme`], with an explicit [`SystemThemeMode`] so
/// host-driven shells can keep their own light/dark setting while still syncing
/// high contrast, accent colours, motion preference, and popup backdrops.
///
/// No-op on non-Windows platforms.
pub fn init_system_theme_with_mode(mode: SystemThemeMode, cx: &mut App) {
    #[cfg(windows)]
    {
        system_theme::init(mode, cx);
        if kr_ui::composition_layer::system_composition_enabled() {
            kr_ui::compositor_progress::install_progress_compositor(
                address_composition::create,
                cx,
            );
            kr_ui::compositor_sprite::install_sprite_compositor(sprite_composition::create, cx);
            kr_ui::voice_glow::install_voice_glow_compositor(voice_glow::create, cx);
            kr_ui::compositor_backdrop::install_backdrop_compositor(
                backdrop_composition::create,
                cx,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = (mode, cx);
}

/// Registers the Windows Spell Checking API (`ISpellChecker`) backend with
/// `kr_ui` on a lazily spawned background MTA worker thread.
///
/// No-op on non-Windows platforms.
pub fn init_spell_checker(cx: &mut App) {
    #[cfg(windows)]
    spell_check::init_spell_checker(cx);
    #[cfg(not(windows))]
    let _ = cx;
}

/// Returns the system pointer drag threshold `(SM_CXDRAG, SM_CYDRAG)` in
/// physical pixels (`tab_list_drag.cpp:39-41`), falling back to `(4.0, 4.0)`.
#[must_use]
pub fn system_drag_threshold() -> (f32, f32) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};
        // SAFETY: `GetSystemMetrics` is a pure read of Win32 system metrics.
        let cx = unsafe { GetSystemMetrics(SM_CXDRAG) };
        // SAFETY: `GetSystemMetrics` is a pure read of Win32 system metrics.
        let cy = unsafe { GetSystemMetrics(SM_CYDRAG) };
        let dx = if cx > 0 { cx as f32 } else { 4.0 };
        let dy = if cy > 0 { cy as f32 } else { 4.0 };
        (dx, dy)
    }
    #[cfg(not(windows))]
    {
        (4.0, 4.0)
    }
}

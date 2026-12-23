//! Settings palette, high-contrast overrides, and accent ink resolution
//! (ported from `settings_style.hpp:13-96`).

use gpui::{App, Pixels, Rgba};
use kr_core::{core::color::Color, presentation::settings::pages::settings_accent_uses_dark_text};
use kr_ui::{
    ActiveTheme as _,
    tokens::settings::{SETTINGS, SettingsPalette},
};

/// Resolved colours used across every Settings page, row, and control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SettingsStyle {
    pub background: Rgba,
    pub surface: Rgba,
    pub border: Rgba,
    pub foreground: Rgba,
    pub secondary: Rgba,
    pub accent: Rgba,
    pub accent_ink: Rgba,
    pub high_contrast: bool,
    pub dark: bool,
    /// `SETTINGS.card_radius` through the Corners setting.
    pub card_radius: Pixels,
}

impl SettingsStyle {
    /// Resolves the active light, dark, or high-contrast Settings palette from
    /// the global theme.
    #[must_use]
    pub(crate) fn resolve(cx: &App) -> Self {
        let theme = cx.theme();
        let dark = theme.appearance == kr_ui::Appearance::Dark;
        let card_radius = theme.resolve_radius(SETTINGS.card_radius);
        if theme.system.high_contrast {
            let background = theme
                .system
                .background
                .unwrap_or(theme.palette.window_background);
            let foreground = theme.system.foreground.unwrap_or(theme.palette.text);
            let secondary = theme.system.disabled_text.unwrap_or(foreground);
            let accent = theme.system.accent.unwrap_or(foreground);
            return Self {
                background,
                surface: background,
                border: foreground,
                foreground,
                secondary,
                accent,
                accent_ink: accent_ink_for(accent),
                high_contrast: true,
                dark,
                card_radius,
            };
        }
        let palette = if dark {
            SettingsPalette::DARK
        } else {
            SettingsPalette::LIGHT
        };
        let accent = theme.accent;
        Self {
            background: palette.background,
            surface: palette.surface,
            border: palette.border,
            foreground: palette.foreground,
            secondary: palette.secondary,
            accent,
            accent_ink: accent_ink_for(accent),
            high_contrast: false,
            dark,
            card_radius,
        }
    }
}

/// Chooses light or dark foreground ink for filled accent controls
/// (`settings_accent_uses_dark_text`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "channel is clamped to 0.0..=1.0 before scaling to u8"
)]
#[must_use]
pub(crate) fn accent_ink_for(accent: Rgba) -> Rgba {
    let to_u8 = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    let color = Color::from_argb(255, to_u8(accent.r), to_u8(accent.g), to_u8(accent.b));
    if settings_accent_uses_dark_text(color) {
        SETTINGS.accent_dark_text
    } else {
        SETTINGS.accent_light_text
    }
}

//! Settings palette, high-contrast overrides, and accent ink resolution
//! (ported from `settings_style.hpp:13-96`).

use gpui::{App, Pixels, Rgba};
use kr_core::{core::color::Color, presentation::settings::pages::settings_accent_uses_dark_text};
use kr_ui::{ActiveTheme as _, Look, Theme, tokens::settings::SETTINGS};

/// Buttons and fields of the Settings pages in the theme's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SettingsControls {
    pub button_fill: Rgba,
    pub button_hover: Rgba,
    /// The fill of a pressed button, where the look has one.
    pub button_pressed: Option<Rgba>,
    pub button_border: Rgba,
    /// Whether the outline takes the accent under the pointer.
    pub button_accent_hover: bool,
    pub button_radius: Pixels,
    pub button_min_height: Pixels,
    pub button_padding_inline: Pixels,
    pub field_fill: Rgba,
    pub field_border: Rgba,
    pub field_radius: Pixels,
}

impl SettingsControls {
    fn resolve(theme: &Theme, surface: Rgba, border: Rgba) -> Self {
        let sizes = &theme.sizes.settings;
        let button = theme.button_paint(surface, border);
        let field = theme.field_paint(surface, border);
        Self {
            button_fill: button.rest,
            button_hover: button.hover,
            button_pressed: button.pressed,
            button_border: button.border,
            button_accent_hover: button.hover_border.is_some(),
            button_radius: theme.corner(|corners| corners.button, sizes.card_radius),
            button_min_height: sizes.button_min_height,
            button_padding_inline: sizes.button_padding_inline,
            field_fill: field.rest,
            field_border: field.border,
            field_radius: theme.corner(|corners| corners.field, sizes.card_radius),
        }
    }
}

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
    /// A card's corners through the Corners setting.
    pub card_radius: Pixels,
    /// The space between a card's edge and its rows.
    pub row_inset: Pixels,
    pub controls: SettingsControls,
}

impl SettingsStyle {
    /// Resolves the active light, dark, or high-contrast Settings palette from
    /// the global theme.
    #[must_use]
    pub(crate) fn resolve(cx: &App) -> Self {
        let theme = cx.theme();
        let dark = theme.appearance == kr_ui::Appearance::Dark;
        let card_radius = theme.resolve_radius(theme.sizes.settings.card_radius);
        let row_inset = theme.sizes.settings.row_inset;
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
                accent_ink: settings_ink(accent),
                high_contrast: true,
                dark,
                card_radius,
                row_inset,
                controls: SettingsControls::resolve(theme, background, foreground),
            };
        }
        let palette = theme.settings;
        let accent = theme.accent;
        Self {
            background: palette.background,
            surface: palette.surface,
            border: palette.border,
            foreground: palette.foreground,
            secondary: palette.secondary,
            accent,
            accent_ink: accent_ink_of(theme),
            high_contrast: false,
            dark,
            card_radius,
            row_inset,
            controls: SettingsControls::resolve(theme, palette.surface, palette.border),
        }
    }
}

/// The fill behind the navigation. `None` lets Windows' material through.
#[must_use]
pub(crate) fn navigation_fill(theme: &Theme, style: &SettingsStyle) -> Option<Rgba> {
    uncovered_fill(theme, style.high_contrast, style.background)
}

/// The fill of the parts of a tool window that show Windows' material, or
/// `None` where it can. High contrast gets `solid`.
#[must_use]
pub(crate) fn uncovered_fill(theme: &Theme, high_contrast: bool, solid: Rgba) -> Option<Rgba> {
    if high_contrast {
        Some(solid)
    } else if cfg!(target_os = "windows") && theme.look == Look::Windows {
        None
    } else {
        Some(theme.palette.window_background)
    }
}

/// The ink on fills of the theme's accent.
#[must_use]
pub(crate) fn accent_ink_of(theme: &Theme) -> Rgba {
    if theme.look == Look::Windows {
        settings_ink(theme.accent)
    } else {
        theme.accent_ink()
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
fn settings_ink(accent: Rgba) -> Rgba {
    let to_u8 = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    let color = Color::from_argb(255, to_u8(accent.r), to_u8(accent.g), to_u8(accent.b));
    if settings_accent_uses_dark_text(color) {
        SETTINGS.accent_dark_text
    } else {
        SETTINGS.accent_light_text
    }
}

//! Setup's palette and type scale (`onboarding_style.cpp`).

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Pixels, Rgba, SharedString, div, px, relative};
use kr_core::{
    core::color::Color,
    presentation::{library::palette::accent_button_color, onboarding::geometry::onboarding_rem},
};
use kr_ui::{
    ActiveTheme as _, Appearance,
    color::{accent_ink, layer_over},
    tokens::settings::{ONBOARDING, OnboardingPalette},
};

use crate::chrome::backdrop::core_color_to_rgba;

/// Setup's sizes are in rem.
pub(super) const fn rem(value: f32) -> Pixels {
    px(onboarding_rem(value))
}

/// The gap between the parts of a screen.
pub(super) const GAP: Pixels = rem(ONBOARDING.card_gap_rem);
/// The gap between related controls.
pub(super) const HALF_GAP: Pixels = px(onboarding_rem(ONBOARDING.card_gap_rem) / 2.0);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct OnboardingStyle {
    pub card: Rgba,
    pub field: Rgba,
    pub tile: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub secondary: Rgba,
    pub radio: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    /// The veil before the theme blooms over it.
    pub neutral: Rgba,
    pub family: SharedString,
    pub high_contrast: bool,
    pub appearance: Appearance,
    pub font_scale: f32,
}

impl OnboardingStyle {
    pub(super) fn resolve(accent: Color, cx: &App) -> Self {
        let theme = cx.theme();
        let dark = theme.appearance == Appearance::Dark;
        let palette = if dark {
            OnboardingPalette::DARK
        } else {
            OnboardingPalette::LIGHT
        };
        let family = theme.typography.family.clone();
        let font_scale = f32::from(theme.scale_font(px(100.0))) / 100.0;
        if theme.system.high_contrast {
            let card = theme.system.background.unwrap_or(theme.palette.overlay);
            let text = theme.system.foreground.unwrap_or(theme.palette.text);
            return Self {
                card,
                field: card,
                tile: card,
                border: text,
                text,
                secondary: text,
                radio: text,
                accent: theme.system.accent.unwrap_or(theme.palette.selection),
                on_accent: card,
                neutral: card,
                family,
                high_contrast: true,
                appearance: theme.appearance,
                font_scale,
            };
        }
        if theme.look_colors().is_some() {
            let accent = if accent.a() == 0 {
                theme.accent
            } else {
                core_color_to_rgba(accent)
            };
            return Self {
                card: theme.palette.overlay,
                field: theme.palette.page_background,
                tile: layer_over(theme.palette.overlay, theme.palette.pill),
                border: theme.palette.separator,
                text: theme.palette.text,
                secondary: theme.palette.text_muted,
                radio: theme.palette.text_muted,
                accent,
                on_accent: accent_ink(accent),
                neutral: theme.palette.gradient_base,
                family,
                high_contrast: false,
                appearance: theme.appearance,
                font_scale,
            };
        }
        Self {
            card: palette.card,
            field: palette.field,
            tile: palette.tile,
            border: palette.border,
            text: palette.text,
            secondary: Rgba {
                a: palette.text.a * ONBOARDING.secondary_opacity,
                ..palette.text
            },
            radio: palette.radio,
            accent: core_color_to_rgba(accent_button_color(accent, dark)),
            on_accent: OnboardingPalette::LIGHT.card,
            neutral: theme.palette.gradient_base,
            family,
            high_contrast: false,
            appearance: theme.appearance,
            font_scale,
        }
    }

    /// A font size in rem, following the interface text size.
    pub(super) fn font(&self, value: f32) -> Pixels {
        rem(value) * self.font_scale
    }

    /// A block of text at `size` rem.
    pub(super) fn words(&self, size: f32, ink: Rgba, text: impl Into<SharedString>) -> Div {
        div()
            .text_size(self.font(size))
            .text_color(ink)
            .child(text.into())
    }

    /// The paragraph under a title.
    pub(super) fn body(&self, text: impl Into<SharedString>) -> Div {
        self.words(ONBOARDING.body_rem, self.secondary, text)
            .line_height(relative(ONBOARDING.body_line_height))
    }

    /// A control's name.
    pub(super) fn label(&self, size: f32, ink: Rgba, text: impl Into<SharedString>) -> Div {
        self.words(size, ink, text)
            .font_weight(FontWeight::SEMIBOLD)
    }
}

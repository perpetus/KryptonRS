//! Accent contrast for icons displayed against several menu backgrounds.

use std::cmp::Ordering;

use crate::core::{
    color::Color,
    contrast::{contrast, relative_luminance},
};
use crate::presentation::library::palette::clamp_lightness;

/// Find the closest lightness that meets the minimum contrast on every
/// background. A transparent result leaves the icon on its default color.
#[must_use]
#[expect(
    clippy::manual_midpoint,
    reason = "The colour search retains the expression and rounding order of the source"
)]
pub fn icon_accent(accent: Color, backgrounds: &[Color], minimum_contrast: f32) -> Color {
    if accent.a() == 0 {
        return Color::default();
    }
    let accent = accent.with_alpha(255);
    let legible = |candidate| {
        let light = relative_luminance(candidate);
        backgrounds.iter().all(|&background| {
            contrast(light, relative_luminance(background)).partial_cmp(&minimum_contrast)
                != Some(Ordering::Less)
        })
    };
    if legible(accent) {
        return accent;
    }
    let lighter = legible(clamp_lightness(accent, [1.0, 1.0]));
    let darker = legible(clamp_lightness(accent, [0.0, 0.0]));
    if !lighter && !darker {
        return Color::default();
    }

    let limit = |lighten| {
        let mut low = 0.0;
        let mut high = 1.0;
        let endpoint = if lighten { 1.0 } else { 0.0 };
        let mut result = clamp_lightness(accent, [endpoint, endpoint]);
        for _ in 0..10 {
            let mid = (low + high) * 0.5;
            let range = if lighten {
                [mid, 1.0]
            } else {
                [0.0, 1.0 - mid]
            };
            let candidate = clamp_lightness(accent, range);
            if legible(candidate) {
                high = mid;
                result = candidate;
            } else {
                low = mid;
            }
        }
        result
    };
    if !(lighter && darker) {
        return limit(lighter);
    }
    let light = limit(true);
    let dark = limit(false);
    let source = relative_luminance(accent);
    if relative_luminance(light) - source < source - relative_luminance(dark) {
        light
    } else {
        dark
    }
}

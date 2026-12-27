//! Colour conversions and contrast maths over GPUI [`Rgba`].
//!
//! KryptonUI's design tokens encode colours as `#AARRGGBB` (or opaque
//! `#RRGGBB`). [`argb`] and [`rgb`] convert those literals directly to
//! [`Rgba`] at compile time so token tables match `design/tokens.json`
//! without manual channel reordering.

use gpui::Rgba;

use crate::tokens::chrome::LIGHT_CHROME;
use crate::tokens::workspace::THEME;

/// Converts a packed `0xAARRGGBB` token literal into a GPUI [`Rgba`].
#[must_use]
pub const fn argb(value: u32) -> Rgba {
    Rgba {
        r: ((value >> 16) & 0xFF) as f32 / 255.0,
        g: ((value >> 8) & 0xFF) as f32 / 255.0,
        b: (value & 0xFF) as f32 / 255.0,
        a: ((value >> 24) & 0xFF) as f32 / 255.0,
    }
}

/// Converts an opaque `0xRRGGBB` token literal into a GPUI [`Rgba`].
#[must_use]
pub const fn rgb(value: u32) -> Rgba {
    argb(0xFF00_0000 | (value & 0x00FF_FFFF))
}

/// Returns `color` with its alpha replaced by `opacity` clamped to `0.0..=1.0`.
#[must_use]
pub fn with_opacity(color: Rgba, opacity: f32) -> Rgba {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    Rgba { a: alpha, ..color }
}

/// Returns `color` with `fraction` of its own opacity, as a fill of the text
/// colour is given.
#[must_use]
pub const fn wash(color: Rgba, fraction: f32) -> Rgba {
    Rgba {
        a: color.a * fraction,
        ..color
    }
}

/// Above this luminance white no longer reads on an accent. Desktops draw
/// white on every accent they offer, the lightest of which is just below it.
const DARK_INK_LUMINANCE: f64 = 0.45;

/// Text and icons over a fill of `accent`: white, as desktops draw them, or
/// black on an accent that is too light for it.
#[must_use]
pub fn accent_ink(accent: Rgba) -> Rgba {
    if relative_luminance(accent) > DARK_INK_LUMINANCE {
        argb(0xE600_0000)
    } else {
        rgb(0xFF_FFFF)
    }
}

/// Returns `color` with full opacity (`a = 1.0`).
#[must_use]
pub const fn opaque(color: Rgba) -> Rgba {
    Rgba { a: 1.0, ..color }
}

/// Linearly blends `from` toward `to` by `t` (`0.0..=1.0`), quantized to
/// 8-bit sRGB channels to match KryptonUI's `Mix`.
#[must_use]
pub fn mix(from: Rgba, to: Rgba, t: f32) -> Rgba {
    fn channel(a: f32, b: f32, t: f32) -> f32 {
        let a8 = (a * 255.0).round();
        let b8 = (b * 255.0).round();
        (a8 + (b8 - a8) * t).round().clamp(0.0, 255.0) / 255.0
    }

    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: channel(from.r, to.r, t),
        g: channel(from.g, to.g, t),
        b: channel(from.b, to.b, t),
        a: channel(from.a, to.a, t),
    }
}

/// WCAG relative luminance matching KryptonUI's `native_theme.cpp`.
#[must_use]
pub fn relative_luminance(color: Rgba) -> f64 {
    fn linear(channel: f32) -> f64 {
        let srgb = f64::from((channel * 255.0).round()) / 255.0;
        if srgb <= 0.03928 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    }

    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// Contrast ratio between two colours (`1.0..=21.0`).
#[must_use]
pub fn contrast_ratio(first: Rgba, second: Rgba) -> f64 {
    let a = relative_luminance(first) + 0.05;
    let b = relative_luminance(second) + 0.05;
    a.max(b) / a.min(b)
}

/// Maps workspace theme opacity onto the light-mode layer alpha curve
/// (`0.20..=0.88` squared), matching `LightWorkspaceAlpha`.
#[must_use]
pub fn light_workspace_alpha(opacity: f32) -> f32 {
    let span = THEME.max_opacity - THEME.min_opacity;
    let intensity = ((opacity - THEME.min_opacity) / span).clamp(0.0, 1.0);
    let sq = intensity * intensity;
    LIGHT_CHROME.min_layer_alpha
        + (LIGHT_CHROME.max_layer_alpha - LIGHT_CHROME.min_layer_alpha) * sq
}

/// Chooses tinted dark or light chrome ink with the stronger contrast over a
/// light workspace background, matching `LightChromeInk` in `native_theme.cpp`.
#[must_use]
pub fn light_chrome_ink(workspace_opacity: f32, primary: Rgba) -> Rgba {
    let background = mix(
        LIGHT_CHROME.underlay,
        opaque(primary),
        light_workspace_alpha(workspace_opacity),
    );
    let dark = mix(
        LIGHT_CHROME.dark_ink,
        opaque(primary),
        LIGHT_CHROME.text_tint,
    );
    let light = mix(
        LIGHT_CHROME.light_ink,
        opaque(primary),
        LIGHT_CHROME.text_tint,
    );
    let floor = relative_luminance(background) + 0.05;
    let score = |ink: Rgba| {
        let title = relative_luminance(mix(background, ink, LIGHT_CHROME.text_opacity)) + 0.05;
        floor.max(title) / floor.min(title)
    };
    if score(dark) >= score(light) {
        dark
    } else {
        light
    }
}

/// Composites `overlay` over opaque `base` using `overlay.a` (matching
/// `Layer` in `icon_accent_win.cpp:13-15`).
#[must_use]
pub fn layer_over(base: Rgba, overlay: Rgba) -> Rgba {
    mix(opaque(base), opaque(overlay), overlay.a)
}

fn srgb_to_linear_f32(channel: f32) -> f32 {
    let srgb = (channel.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_f32(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.003_130_8 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) / 255.0
}

/// Clamps sRGB `color` to the OKLab lightness interval `[low, high]` while
/// preserving chroma and hue (matching `ClampLightness` in
/// `presentation/library_palette.cpp` and `kr_core::presentation::library::palette`).
#[expect(
    clippy::excessive_precision,
    reason = "matches KryptonUI OKLab matrix coefficients"
)]
#[must_use]
pub fn clamp_lightness(color: Rgba, [low, high]: [f32; 2]) -> Rgba {
    let red = srgb_to_linear_f32(color.r);
    let green = srgb_to_linear_f32(color.g);
    let blue = srgb_to_linear_f32(color.b);
    let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let medium = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    let lightness = (0.210_454_255_3 * long + 0.793_617_785_0 * medium - 0.004_072_046_8 * short)
        .clamp(low, high);
    let chroma_a = 1.977_998_495_1 * long - 2.428_592_205_0 * medium + 0.450_593_709_9 * short;
    let chroma_b = 0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766_0 * short;
    let l = lightness + 0.396_337_777_4 * chroma_a + 0.215_803_757_3 * chroma_b;
    let m = lightness - 0.105_561_345_8 * chroma_a - 0.063_854_172_8 * chroma_b;
    let s = lightness - 0.089_484_177_5 * chroma_a - 1.291_485_548_0 * chroma_b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    Rgba {
        r: linear_to_srgb_f32(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        g: linear_to_srgb_f32(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        b: linear_to_srgb_f32(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s),
        a: 1.0,
    }
}

/// Finds the closest OKLab lightness to `accent` meeting `minimum_contrast`
/// against every background in `backgrounds` (matching `IconAccent` in
/// `presentation/icon_accent.cpp` and `icon_accent_win.cpp:22-24`).
#[must_use]
#[expect(
    clippy::manual_midpoint,
    reason = "preserves KryptonUI lightness search expression"
)]
pub fn icon_accent(accent: Rgba, backgrounds: &[Rgba], minimum_contrast: f32) -> Option<Rgba> {
    if accent.a <= 0.0 {
        return None;
    }
    let accent = opaque(accent);
    let min_ratio = f64::from(minimum_contrast);
    let legible = |candidate: Rgba| {
        backgrounds
            .iter()
            .all(|&bg| contrast_ratio(candidate, bg) >= min_ratio)
    };
    if legible(accent) {
        return Some(accent);
    }
    let lighter = legible(clamp_lightness(accent, [1.0, 1.0]));
    let darker = legible(clamp_lightness(accent, [0.0, 0.0]));
    if !lighter && !darker {
        return None;
    }

    let limit = |lighten: bool| {
        let mut low = 0.0_f32;
        let mut high = 1.0_f32;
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
        return Some(limit(lighter));
    }
    let light = limit(true);
    let dark = limit(false);
    let source = relative_luminance(accent);
    if relative_luminance(light) - source < source - relative_luminance(dark) {
        Some(light)
    } else {
        Some(dark)
    }
}

/// Converts a GPUI [`Rgba`] into quantized 8-bit `(r, g, b, a)` channels.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "channel is clamped to [0.0, 1.0], scaled by 255.0, and rounded into 0..=255"
)]
pub fn rgba_to_u8(color: Rgba) -> [u8; 4] {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [ch(color.r), ch(color.g), ch(color.b), ch(color.a)]
}

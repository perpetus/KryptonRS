//! Library control colors derived from the workspace accent.

use crate::core::{
    color::{Color, mix},
    contrast::srgb_channel_to_linear,
};
use crate::metrics::library as tokens;

/// Shared colors of Library cards, controls and the pending download badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryPalette {
    pub accent: Color,
    pub accent_text: Color,
    pub card: Color,
    pub card_outline: Color,
    pub badge: Color,
    pub badge_track: Color,
    pub progress: Color,
    pub opt_in: Color,
    pub opt_in_border: Color,
    pub icon: Color,
    pub icon_fill: Color,
    pub pill: Color,
    pub pill_hover: Color,
    pub tab_hover: Color,
    pub tab_active: Color,
}

/// Use neutral gray when the workspace does not specify an accent.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded colour channels to bytes"
)]
pub fn library_palette(accent: Color, dark: bool, text: Color) -> LibraryPalette {
    const WHITE: Color = Color(0xffff_ffff);
    const BLACK: Color = Color(0xff00_0000);
    let primary = if accent.a() != 0 {
        accent.with_alpha(255)
    } else {
        Color(0xff80_8080)
    };
    let surface = if dark { BLACK } else { WHITE };
    let icon = clamp_lightness(
        primary,
        if dark {
            tokens::ICON_DARK
        } else {
            tokens::ICON_LIGHT
        },
    );
    let alpha = |amount: f32| text.with_alpha((amount * f32::from(text.a())).round() as u8);
    LibraryPalette {
        accent: accent_button_color(primary, dark),
        accent_text: WHITE,
        card: mix(surface, primary, tokens::MEDIA_CARD_PRIMARY_MIX),
        card_outline: if dark {
            tokens::MEDIA_CARD_OUTLINE_DARK
        } else {
            Color(0)
        },
        badge: mix(primary, if dark { Color(0x8000_0000) } else { WHITE }, 0.8),
        badge_track: mix(primary, if dark { WHITE } else { Color(0xcc00_0000) }, 0.7),
        progress: mix(primary, if dark { WHITE } else { BLACK }, 0.3),
        opt_in: if dark {
            tokens::OPT_IN_DARK
        } else {
            tokens::OPT_IN_LIGHT
        },
        opt_in_border: if dark {
            tokens::OPT_IN_BORDER_DARK
        } else {
            tokens::OPT_IN_BORDER_LIGHT
        },
        icon,
        icon_fill: mix(icon, surface, tokens::ICON_FILL_MIX),
        pill: alpha(tokens::PILL_ALPHA),
        pill_hover: alpha(tokens::PILL_HOVER_ALPHA),
        tab_hover: alpha(tokens::TAB_HOVER_ALPHA),
        tab_active: alpha(tokens::TAB_ACTIVE_ALPHA),
    }
}

/// Clamp the primary action color to the scheme's OKLab lightness range.
#[must_use]
pub fn accent_button_color(primary: Color, dark: bool) -> Color {
    clamp_lightness(
        primary,
        if dark {
            tokens::ACCENT_DARK
        } else {
            tokens::ACCENT_LIGHT
        },
    )
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded colour channels to bytes"
)]
fn from_linear(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.0031308 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// Convert sRGB to OKLab and back while preserving chroma and hue.
#[expect(
    clippy::excessive_precision,
    reason = "Keep the source OKLab coefficients"
)]
#[must_use]
pub fn clamp_lightness(color: Color, [low, high]: [f32; 2]) -> Color {
    let [red, green, blue] = [color.r(), color.g(), color.b()].map(srgb_channel_to_linear);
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
    Color::from_argb(
        255,
        from_linear(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        from_linear(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        from_linear(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s),
    )
}

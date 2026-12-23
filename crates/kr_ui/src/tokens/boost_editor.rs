//! Boost editor view tokens from `design/tokens.json` (`boostEditor`).
//!
//! The panel's width, padding, row heights and palette metrics drive layout
//! maths, so they live in `kr_core::metrics::boost`.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Panel and button corner radius before the user's corner setting.
pub const RADIUS: Pixels = px(6.0);
/// Palette frame corner radius before the user's corner setting.
pub const PALETTE_RADIUS: Pixels = px(8.0);
/// Shuffle and close button size.
pub const HEADER_BUTTON_SIZE: Pixels = px(24.0);
/// Rim of the two colour knobs.
pub const KNOB_BORDER: Pixels = px(3.0);
/// Button label size.
pub const FONT_SIZE: Pixels = px(13.333_333);
/// Button icon size.
pub const ICON_SIZE: Pixels = px(14.0);
/// Flyout labels and the validation message.
pub const LABEL_SIZE: Pixels = px(12.0);
/// Line height of [`LABEL_SIZE`] text.
pub const LABEL_LINE: Pixels = px(16.0);
/// Boost name in the header.
pub const HEADER_SIZE: Pixels = px(12.0);
/// Height of the Custom CSS box.
pub const CODE_HEIGHT: Pixels = px(300.0);
/// Pointer travel that turns a press into a drag.
pub const DRAG_THRESHOLD: f32 = 4.0;
/// Opacity of a mode button that is switched off.
pub const OFF_OPACITY: f32 = 0.45;
/// Slider step of the colour settings.
pub const COLOR_STEP: f32 = 0.01;
/// Slider step of the text size, in percent.
pub const SIZE_STEP: f32 = 5.0;
/// Range of the text size slider, in percent.
pub const SIZE_MIN: f32 = 50.0;
pub const SIZE_MAX: f32 = 200.0;

/// One appearance's editor colours (`boostEditor.light` and `.dark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostPalette {
    pub background: Rgba,
    pub header: Rgba,
    pub tile: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub dots: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub default_background: Rgba,
    pub default_foreground: Rgba,
}

impl BoostPalette {
    pub const LIGHT: Self = Self {
        background: argb(0xFFF7_F7F6),
        header: argb(0xFFE7_E7E6),
        tile: argb(0xFFE5_E5E4),
        text: argb(0xFF19_1919),
        muted: argb(0xFF55_5555),
        dots: argb(0xFFD0_D0D0),
        accent: argb(0xFF51_47BA),
        accent_text: argb(0xFFFF_FFFF),
        default_background: argb(0xFFBD_BDBD),
        default_foreground: argb(0xFF45_4545),
    };

    pub const DARK: Self = Self {
        background: argb(0xFF17_1716),
        header: argb(0xFF27_2726),
        tile: argb(0xFF26_2625),
        text: argb(0xFFF4_F4F4),
        muted: argb(0xFFBF_BFBF),
        dots: argb(0xFF39_3939),
        accent: argb(0xFF51_47BA),
        accent_text: argb(0xFFFF_FFFF),
        default_background: argb(0xFFBD_BDBD),
        default_foreground: argb(0xFF45_4545),
    };
}

/// WinUI `TextBox` defaults the native flyouts inherit
/// (`TextControlThemeMinHeight`, `ControlCornerRadius`,
/// `TextControlThemePadding`, `TextBoxTopHeaderMargin`).
pub mod text_box {
    use gpui::{Pixels, Rgba, px};

    use crate::color::argb;

    pub const MIN_HEIGHT: Pixels = px(32.0);
    pub const RADIUS: Pixels = px(4.0);
    pub const PADDING_LEFT: Pixels = px(10.0);
    pub const PADDING_RIGHT: Pixels = px(6.0);
    pub const HEADER_GAP: Pixels = px(8.0);
    pub const HEADER_SIZE: Pixels = px(14.0);
    pub const TEXT_SIZE: Pixels = px(14.0);
    /// `ControlFillColorDefault`.
    pub const FILL_LIGHT: Rgba = argb(0xB3FF_FFFF);
    pub const FILL_DARK: Rgba = argb(0x0FFF_FFFF);
    /// `ControlStrokeColorDefault`.
    pub const STROKE_LIGHT: Rgba = argb(0x0F00_0000);
    pub const STROKE_DARK: Rgba = argb(0x12FF_FFFF);
}

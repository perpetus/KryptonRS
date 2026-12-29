//! WinUI ContentDialog resources for the split chooser.

use gpui::{Pixels, Rgba, px};

use crate::{color::argb, tokens::motion::CubicBezier};

/// Background brush transition in the standard WinUI Button template.
pub const GLANCE_BUTTON_FADE_MS: f32 = 83.0;

/// Default and high-contrast resources in the WinUI ContentDialog template.
pub mod dialog {
    use super::{CubicBezier, Pixels, Rgba, argb, px};

    pub const BASE_LIGHT: Rgba = argb(0xfff3_f3f3);
    pub const BASE_DARK: Rgba = argb(0xff20_2020);
    pub const CONTENT_LIGHT: Rgba = argb(0xffff_ffff);
    pub const CONTENT_DARK: Rgba = argb(0x0dff_ffff);
    pub const RULE_LIGHT: Rgba = argb(0x0f00_0000);
    pub const RULE_DARK: Rgba = argb(0x1900_0000);
    pub const STROKE: Rgba = argb(0x6675_7575);
    pub const SMOKE: Rgba = argb(0x4d00_0000);
    pub const STROKE_WIDTH: Pixels = px(1.0);
    pub const CONTRAST_STROKE_WIDTH: Pixels = px(2.0);
    pub const PADDING: Pixels = px(24.0);
    pub const HEADER_GAP: Pixels = px(12.0);
    pub const MIN_HEIGHT: Pixels = px(184.0);
    pub const MAX_HEIGHT: Pixels = px(756.0);
    pub const TITLE_SIZE: Pixels = px(20.0);
    pub const BUTTON_GAP: Pixels = px(8.0);
    pub const BUTTON_HEIGHT: Pixels = px(32.0);
    pub const REST_SCALE: f32 = 1.05;
    pub const FADE_MS: f32 = 83.0;
    pub const SCALE_IN_MS: f32 = 250.0;
    pub const SCALE_OUT_MS: f32 = 167.0;
    pub const CHECK_SIZE: Pixels = px(20.0);
    pub const CHECK_RADIUS: Pixels = px(3.0);
    pub const CHECK_INDENT: Pixels = px(14.0);
    pub const CHECK_MARK_SIZE: Pixels = px(12.0);
    pub const CHECK_GAP: Pixels = px(8.0);
    pub const CHECK_OFFSET: Pixels = px(1.0);
    pub const ROW_GAP: Pixels = px(6.0);
    pub const ROW_MARGIN_INLINE: Pixels = px(4.0);
    pub const ROW_MARGIN_BLOCK: Pixels = px(2.0);
    pub const ROW_RADIUS: Pixels = px(4.0);
    pub const ROW_FILL_LIGHT: Rgba = argb(0x0900_0000);
    pub const ROW_FILL_DARK: Rgba = argb(0x0fff_ffff);
    pub const ROW_ALT_LIGHT: Rgba = argb(0x0600_0000);
    pub const ROW_ALT_DARK: Rgba = argb(0x0aff_ffff);
    pub const CHECK_STROKE_LIGHT: Rgba = argb(0x7200_0000);
    pub const CHECK_STROKE_DARK: Rgba = argb(0x8bff_ffff);
    pub const CHECK_FILL_LIGHT: Rgba = argb(0x0600_0000);
    pub const CHECK_FILL_DARK: Rgba = argb(0x1900_0000);
    pub const ACCENT_INK_LIGHT: Rgba = argb(0xffff_ffff);
    pub const ACCENT_INK_DARK: Rgba = argb(0xff00_0000);
    pub const SCALE_CURVE: CubicBezier = CubicBezier::new(0.0, 0.0, 0.0, 1.0);
}

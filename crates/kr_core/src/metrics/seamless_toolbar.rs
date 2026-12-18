//! Design values used to keep seamless toolbar overlays legible.

use crate::core::color::Color;

pub const LIGHT_INK: Color = Color(0xFFFF_FFFF);
pub const DARK_INK: Color = Color(0xFF00_0000);
pub const FIELD_OPACITY: f32 = 0.08;
pub const MIN_OVERLAY_OPACITY: f32 = 0.04;
pub const TARGET_CONTRAST: f32 = 4.5;

pub(crate) const fn button_fills(dark: bool) -> (Color, Color) {
    if dark {
        (Color(0x12FF_FFFF), Color(0x1AFF_FFFF))
    } else {
        (Color(0x1210_1010), Color(0x1A10_1010))
    }
}

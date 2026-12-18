//! Tab hover-card dimensions, animation timing and contrast inputs.

use crate::core::color::Color;

pub const WIDTH: f32 = 300.0;
pub const BORDER_WIDTH: f32 = 1.0;
pub const THUMBNAIL_ASPECT_RATIO: f32 = 16.0 / 9.0;
pub const PLACEMENT_GAP: f32 = 12.0;
pub const THEME_TINT: f32 = 0.12;
pub const SHOW_DELAY_MINIMUM_MS: f32 = 300.0;
pub const SHOW_DELAY_MAXIMUM_MS: f32 = 800.0;
pub const SHOW_DELAY_STANDARD_EXTRA_MS: f32 = 500.0;

pub(crate) const DARK_BACKGROUND: Color = Color(0xF517_1717);
pub(crate) const DARK_BORDER: Color = Color(0x26FF_FFFF);
pub(crate) const DARK_THUMBNAIL: Color = Color(0xE61B_1B1B);

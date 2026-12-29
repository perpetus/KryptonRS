//! The bar that searches the page.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

pub const WIDTH: Pixels = px(480.0);
pub const HEIGHT: Pixels = px(44.0);
/// To the edges of the page.
pub const MARGIN: Pixels = px(12.0);
/// To the match that the bar moves away from.
pub const MATCH_GAP: Pixels = px(8.0);
/// In a page narrower than the bar, what the bar leaves out below these widths.
pub const COUNT_MIN_WIDTH: Pixels = px(400.0);
pub const OPTIONS_MIN_WIDTH: Pixels = px(300.0);

pub const PADDING: Pixels = px(6.0);
pub const GAP: Pixels = px(2.0);
pub const FIELD_HEIGHT: Pixels = px(30.0);
pub const FIELD_PADDING: Pixels = px(10.0);
pub const FIELD_GAP: Pixels = px(4.0);
pub const COUNT_PADDING: Pixels = px(6.0);
pub const COUNT_SIZE: Pixels = px(12.0);

pub const TOGGLE_WIDTH: Pixels = px(26.0);
pub const TOGGLE_HEIGHT: Pixels = px(22.0);
pub const TOGGLE_RADIUS: Pixels = px(4.0);
pub const TOGGLE_TEXT_SIZE: Pixels = px(12.0);
pub const TOGGLE_UNDERLINE: Pixels = px(1.0);

pub const BUTTON_SIZE: Pixels = px(28.0);
pub const ICON_SIZE: Pixels = px(16.0);
pub const DISABLED_OPACITY: f32 = 0.45;

/// Text and outline when there is nothing to find or the pattern has a mistake.
pub const ERROR_LIGHT: Rgba = argb(0xFFC4_2B1C);
pub const ERROR_DARK: Rgba = argb(0xFFFF_99A4);

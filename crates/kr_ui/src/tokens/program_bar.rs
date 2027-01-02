//! The bar over the page that shows a program using the browser.

use gpui::{Pixels, px};

pub const WIDTH: Pixels = px(380.0);
/// To the lower edge of the page, and to its sides in a narrow one.
pub const MARGIN: Pixels = px(18.0);
/// Room around the bar for its shadow.
pub const SHADOW_ROOM: Pixels = px(24.0);
pub const SHADOW_BLUR: Pixels = px(8.0);
pub const SHADOW_OFFSET: Pixels = px(4.0);
pub const SHADOW_OPACITY: f32 = 0.28;

pub const PADDING: Pixels = px(8.0);
pub const GAP: Pixels = px(10.0);
pub const TILE: Pixels = px(24.0);
/// Between the button that stops the program and the one that hides the bar.
pub const BUTTON_GAP: Pixels = px(2.0);
pub const STOP_HEIGHT: Pixels = px(28.0);
pub const STOP_PADDING: Pixels = px(12.0);
pub const HIDE_SIZE: Pixels = px(28.0);
pub const HIDE_ICON: Pixels = px(14.0);

/// How the bar comes up.
pub const RISE: Pixels = px(10.0);
pub const RISE_MS: f32 = 180.0;

//! The Media section's large preview and its tiles: colours, type and motion.

use std::time::Duration;

use gpui::{Pixels, Rgba, px};

use super::motion::CubicBezier;
use crate::color::argb;

pub const HEADER_PADDING: Pixels = px(12.0);
pub const HEADER_GAP: Pixels = px(4.0);
pub const BUTTON_SIZE: Pixels = px(30.0);
pub const BUTTON_ICON: Pixels = px(15.0);
pub const TEXT_SIZE: Pixels = px(13.0);
pub const NAME_MARGIN: Pixels = px(6.0);
/// Between the name and the date.
pub const DATE_MARGIN: Pixels = px(8.0);
pub const DATE_OPACITY: f32 = 0.6;
pub const OPEN_PADDING_INLINE: Pixels = px(12.0);
pub const OPEN_HEIGHT: Pixels = px(28.0);
pub const OPEN_FILL: f32 = 0.12;
pub const OPEN_HOVER: f32 = 0.2;

pub const SHADOW_OFFSET: Pixels = px(24.0);
pub const SHADOW_BLUR: Pixels = px(60.0);
pub const SHADOW: Rgba = argb(0x7300_0000);
/// Dims the window behind the card.
pub const SHADE_LIGHT: Rgba = argb(0x80FF_FFFF);
pub const SHADE_DARK: Rgba = argb(0x8000_0000);
/// Behind the picture, over the card's own fill.
pub const STAGE_LIGHT: Rgba = argb(0x0D00_0000);
pub const STAGE_DARK: Rgba = argb(0x4D00_0000);
pub const PICTURE_RADIUS: Pixels = px(8.0);
pub const PLAY_BADGE: Pixels = px(56.0);
pub const PLAY_ICON: Pixels = px(26.0);

/// The picture's way between its tile and the middle of the window.
pub const MORPH_MS: f32 = 250.0;
pub const MORPH_CURVE: CubicBezier = CubicBezier::new(0.22, 1.0, 0.36, 1.0);
/// The card appears around the picture after this part of the way.
pub const CARD_IN_AFTER: f32 = 0.3;
/// When it closes, the card and the shade are gone after this part.
pub const CARD_OUT_BY: f32 = 0.25;
/// Where a card without a visible tile starts to grow.
pub const PLAIN_SCALE: f32 = 0.96;
/// How long the preview waits for its large picture before it opens with the
/// one from the grid.
pub const PICTURE_WAIT: Duration = Duration::from_millis(400);

/// A tile under the pointer grows by `LIBRARY.tile_hover_scale`.
pub const TILE_GROW_MS: f32 = 140.0;
pub const TILE_GROW_CURVE: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
/// The browser also sends the pictures of tiles this close to the visible ones.
pub const TILES_AHEAD: Pixels = px(300.0);

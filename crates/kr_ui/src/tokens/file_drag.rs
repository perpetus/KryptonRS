//! The picture that follows the pointer while a file is dragged out.

use gpui::{Pixels, px};

/// The longest side of the picture. A smaller one keeps its own size.
pub const PICTURE_SIDE: Pixels = px(96.0);
/// The pointer's place in the picture, from its top left corner.
pub const POINTER_X: f32 = 0.5;
pub const POINTER_Y: f32 = 0.75;

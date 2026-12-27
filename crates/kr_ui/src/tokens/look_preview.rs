//! Sizes of the small window that shows a look in Settings.

use gpui::{Pixels, px};

/// The picture's own units are pixels at its full width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookPreviewTokens {
    pub width: f32,
    pub height: f32,
    pub card_width: Pixels,
    pub sidebar: f32,
    pub bar: f32,
    /// Space around the page and between the sidebar's rows.
    pub inset: f32,
    pub row: f32,
    pub caption: f32,
    pub caption_gap: f32,
    pub line: f32,
    pub button_width: f32,
    pub button_height: f32,
    /// Corners are drawn this much smaller than in the interface.
    pub corner_scale: f32,
    pub row_opacity: f32,
    pub text_opacity: f32,
    pub stroke_opacity: f32,
}

/// Default sizes.
pub const LOOK_PREVIEW: LookPreviewTokens = LookPreviewTokens {
    width: 116.0,
    height: 72.0,
    card_width: px(150.0),
    sidebar: 36.0,
    bar: 13.0,
    inset: 4.0,
    row: 9.0,
    caption: 5.0,
    caption_gap: 3.0,
    line: 3.0,
    button_width: 26.0,
    button_height: 11.0,
    corner_scale: 0.45,
    row_opacity: 0.16,
    text_opacity: 0.45,
    stroke_opacity: 0.18,
};

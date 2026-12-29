//! What the Library's Media section needs from the browser.

use crate::core::{geometry::Rect, ids::LibraryItemId};

/// Where the browser plays the preview's video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaPlayerPlace {
    /// In the frame's client area.
    pub bounds: Rect,
    pub radius: f32,
    /// The native window that the video stays above.
    pub owner: usize,
}

/// The pictures and the video that the open Media section shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryMediaView {
    /// The files in the grid's visible part.
    pub items: Vec<LibraryItemId>,
    /// The longest side of a picture in the grid, in pixels.
    pub item_pixels: i32,
    /// The file shown large.
    pub preview: Option<LibraryItemId>,
    /// The most pixels that the large picture can use.
    pub preview_pixels: (i32, i32),
    pub player: Option<MediaPlayerPlace>,
}

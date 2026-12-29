//! Where the Media section's large preview shows its card and its picture.

use crate::{
    core::geometry::Rect,
    metrics::media_preview::{
        HEADER_HEIGHT, MAX_STAGE_HEIGHT, MAX_WIDTH, STAGE_FRACTION, STAGE_PADDING, VIDEO_ASPECT,
        WIDTH_FRACTION,
    },
};

/// The card and the room for its picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MediaPreviewLayout {
    pub card: Rect,
    /// The part of the card below its header.
    pub stage: Rect,
    /// Inside the stage's padding.
    pub picture: Rect,
}

/// Centres the card in a window of `width` by `height`.
#[must_use]
pub fn media_preview_layout(width: f32, height: f32) -> MediaPreviewLayout {
    let card_width = (width * WIDTH_FRACTION).min(MAX_WIDTH).round();
    let stage_height = (height * STAGE_FRACTION).min(MAX_STAGE_HEIGHT).round();
    let card_height = HEADER_HEIGHT + stage_height;
    let card = Rect {
        x: ((width - card_width) / 2.0).round(),
        y: ((height - card_height) / 2.0).round(),
        width: card_width,
        height: card_height,
    };
    let stage = card.inset_edges(0.0, HEADER_HEIGHT, 0.0, 0.0);
    MediaPreviewLayout {
        card,
        stage,
        picture: stage.inset(STAGE_PADDING),
    }
}

/// The size at which a whole picture fits `room`. It is never enlarged.
#[must_use]
pub fn fit_picture(picture: (f32, f32), room: (f32, f32)) -> (f32, f32) {
    if picture.0 <= 0.0 || picture.1 <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (room.0 / picture.0).min(room.1 / picture.1).clamp(0.0, 1.0);
    (picture.0 * scale, picture.1 * scale)
}

/// The largest size for a video in `room`, in the shape of its still picture.
#[must_use]
pub fn fit_video(still: Option<(f32, f32)>, room: (f32, f32)) -> (f32, f32) {
    let aspect = still
        .filter(|(width, height)| *width > 0.0 && *height > 0.0)
        .map_or(VIDEO_ASPECT, |(width, height)| width / height);
    let width = room.0.min(room.1 * aspect).max(0.0);
    (width, width / aspect)
}

/// `size` in the middle of `room`.
#[must_use]
pub fn centered(size: (f32, f32), room: Rect) -> Rect {
    Rect {
        x: room.x + (room.width - size.0) / 2.0,
        y: room.y + (room.height - size.1) / 2.0,
        width: size.0,
        height: size.1,
    }
}

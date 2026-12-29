//! Sizes of the Media section's large preview, in DIPs.

/// The card takes this part of the window's width, up to a limit.
pub const WIDTH_FRACTION: f32 = 0.78;
pub const MAX_WIDTH: f32 = 1100.0;
pub const HEADER_HEIGHT: f32 = 48.0;
/// The part below the header takes this part of the window's height, up to a
/// limit.
pub const STAGE_FRACTION: f32 = 0.64;
pub const MAX_STAGE_HEIGHT: f32 = 620.0;
/// Around the picture.
pub const STAGE_PADDING: f32 = 16.0;
/// A file without a picture shows its icon in a square of this size.
pub const ICON_SIDE: f32 = 128.0;
/// The shape of a video without a still picture.
pub const VIDEO_ASPECT: f32 = 16.0 / 9.0;
/// The longest side of a picture that the browser sends.
pub const MAX_PICTURE_PIXELS: i32 = 4096;

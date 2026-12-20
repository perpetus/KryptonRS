//! XAML layout rounding (`UseLayoutRounding`). XAML rounds every length to
//! whole physical pixels, so a 1 DIP line is 2 px at 150% scale; GPUI keeps
//! fractional lengths. Lines and borders that must match XAML snap here.

use gpui::{Pixels, Window, px};

/// `value` rounded to whole physical pixels at the window's scale, as XAML
/// layout rounding does. A nonzero length stays at least one pixel.
#[must_use]
pub fn round_layout(value: Pixels, window: &Window) -> Pixels {
    round_layout_at(value, window.scale_factor())
}

/// [`round_layout`] at an explicit `scale`, for geometry computed before its
/// window exists.
#[must_use]
pub fn round_layout_at(value: Pixels, scale: f32) -> Pixels {
    if value <= px(0.0) {
        return value;
    }
    let scale = scale.max(0.5);
    px((f32::from(value) * scale).round().max(1.0) / scale)
}

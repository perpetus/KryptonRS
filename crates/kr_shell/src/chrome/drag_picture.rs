//! The picture that follows the pointer while a file is dragged out.

use std::{sync::Arc, time::Duration};

use gpui::{DevicePixels, ExternalFileDragPicture, ImageFrame, RenderImage, Window, point};
use kr_ui::tokens::file_drag::{PICTURE_SIDE, POINTER_X, POINTER_Y};

/// `image` as the window's display shows it beside the pointer.
pub(crate) fn drag_picture(
    image: &RenderImage,
    window: &Window,
) -> Option<ExternalFileDragPicture> {
    let source = image.size(0);
    let pixels = image.as_bytes(0)?;
    let (from_width, from_height) = (
        usize::try_from(source.width.0).ok()?,
        usize::try_from(source.height.0).ok()?,
    );
    let longest = from_width.max(from_height);
    if longest == 0 || pixels.len() != from_width.checked_mul(from_height)?.checked_mul(4)? {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a picture's side is a small positive number of pixels"
    )]
    let side = (f32::from(PICTURE_SIDE) * window.scale_factor())
        .round()
        .max(1.0) as usize;
    let fit = |length: usize| {
        if longest > side {
            (length * side / longest).max(1)
        } else {
            length
        }
    };
    let (width, height) = (fit(from_width), fit(from_height));
    let scaled = shrink(pixels, (from_width, from_height), (width, height));
    let frame = ImageFrame::from_bgra(
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        scaled,
        Duration::ZERO,
    )
    .ok()?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "the pointer lies inside a small picture"
    )]
    let along = |length: usize, part: f32| DevicePixels((length as f32 * part) as i32);
    Some(ExternalFileDragPicture {
        image: Arc::new(RenderImage::from_frames([frame])),
        pointer: point(along(width, POINTER_X), along(height, POINTER_Y)),
    })
}

/// Averages the premultiplied BGRA `pixels` into a picture that isn't larger,
/// with colour channels that aren't premultiplied.
fn shrink(pixels: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let mut out = Vec::with_capacity(to.0 * to.1 * 4);
    let stride = from.0 * 4;
    for y in 0..to.1 {
        let rows = y * from.1 / to.1..((y + 1) * from.1).div_ceil(to.1);
        for x in 0..to.0 {
            let columns = x * from.0 / to.0..((x + 1) * from.0).div_ceil(to.0);
            let mut sum = [0_u32; 4];
            let mut count = 0_u32;
            for row in pixels
                .chunks_exact(stride)
                .skip(rows.start)
                .take(rows.len())
            {
                let pixels = row.as_chunks::<4>().0.iter();
                for pixel in pixels.skip(columns.start).take(columns.len()) {
                    for (total, channel) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(*channel);
                    }
                    count += 1;
                }
            }
            let [blue, green, red, alpha] = sum;
            let colour = |total: u32| {
                let value = (total * 255 + alpha / 2).checked_div(alpha).unwrap_or(0);
                u8::try_from(value).unwrap_or(u8::MAX)
            };
            let cover = (alpha + count / 2).checked_div(count).unwrap_or(0);
            out.extend([
                colour(blue),
                colour(green),
                colour(red),
                u8::try_from(cover).unwrap_or(u8::MAX),
            ]);
        }
    }
    out
}

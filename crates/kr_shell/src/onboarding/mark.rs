//! The product mark, drawn stroke by stroke (`onboarding_mark.cpp`).
//!
//! Each stroke is a capsule with its own four-stop gradient, which the scene's
//! fills cannot express. The mark is small, so it is rasterized here for the
//! frames it takes to draw and kept as one image afterwards.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{AnyElement, Div, ImageFrame, RenderImage, Rgba, div, img};
use kr_ui::tokens::{
    motion::curves,
    settings::{MarkStroke, ONBOARDING, ONBOARDING_MARK, OnboardingMarkTokens},
};

use super::motion::{Clock, Tween};

const MARK: &OnboardingMarkTokens = &ONBOARDING_MARK;
const STROKES: usize = MARK.strokes.len();

pub(super) struct Mark {
    drawn: [Tween; STROKES],
    /// The last image, with the pixels per side and progress it shows.
    image: Option<(u32, [u32; STROKES], Arc<RenderImage>)>,
    /// Images it no longer shows, still held by the window's atlas.
    spent: Vec<Arc<RenderImage>>,
}

impl Mark {
    pub(super) const fn new(now: Instant) -> Self {
        Self {
            drawn: [Tween::rest(1.0, now); STROKES],
            image: None,
            spent: Vec::new(),
        }
    }

    /// Draws the strokes again, one after another.
    pub(super) fn draw(&mut self, clock: Clock) {
        for (index, drawn) in self.drawn.iter_mut().enumerate() {
            *drawn = Tween::run(
                0.0,
                1.0,
                ONBOARDING.card_fade_ms,
                MARK.draw_stagger_ms * index as f32,
                curves::ONBOARDING_EASE_OUT,
                clock,
            );
        }
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.drawn.iter().any(|drawn| drawn.moving(now))
    }

    /// The images to free since the last call.
    pub(super) fn take_spent(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.spent)
    }

    pub(super) fn element(&mut self, now: Instant, scale: f32) -> AnyElement {
        let side = side_pixels(scale);
        let progress = self.drawn.map(|drawn| drawn.value(now));
        let drawn = progress.map(f32::to_bits);
        let fresh = self
            .image
            .as_ref()
            .is_some_and(|(size, shown, _)| *size == side && *shown == drawn);
        if !fresh {
            self.spent
                .extend(self.image.take().map(|(_, _, image)| image));
            self.image = rasterize(side, progress).map(|image| (side, drawn, image));
        }
        let frame: Div = div().flex_none().size(MARK.size);
        match &self.image {
            Some((_, _, image)) => frame
                .child(img(Arc::clone(image)).size_full())
                .into_any_element(),
            None => frame.into_any_element(),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The mark is under a hundred DIPs at a finite display scale"
)]
fn side_pixels(scale: f32) -> u32 {
    (f32::from(MARK.size) * scale.clamp(0.5, 8.0)).ceil() as u32
}

/// A stroke cut to the share of its length drawn so far.
struct Capsule {
    start: (f32, f32),
    axis: (f32, f32),
    inverse_length_squared: f32,
}

impl Capsule {
    fn new(stroke: &MarkStroke, progress: f32) -> Option<Self> {
        if progress <= 0.0 {
            return None;
        }
        let axis = (
            (stroke.x2 - stroke.x1) * progress,
            (stroke.y2 - stroke.y1) * progress,
        );
        let length = axis.0.mul_add(axis.0, axis.1 * axis.1);
        Some(Self {
            start: (stroke.x1, stroke.y1),
            axis,
            inverse_length_squared: if length > 0.0 { 1.0 / length } else { 0.0 },
        })
    }

    fn distance(&self, x: f32, y: f32) -> f32 {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        let along = (dx.mul_add(self.axis.0, dy * self.axis.1) * self.inverse_length_squared)
            .clamp(0.0, 1.0);
        (self.axis.0.mul_add(-along, dx)).hypot(self.axis.1.mul_add(-along, dy))
    }
}

/// The stroke's gradient colour at a point of the artwork.
fn gradient(stroke: &MarkStroke, x: f32, y: f32) -> Rgba {
    let axis = (stroke.gx2 - stroke.gx1, stroke.gy2 - stroke.gy1);
    let length = axis.0.mul_add(axis.0, axis.1 * axis.1).max(f32::EPSILON);
    let at = ((x - stroke.gx1).mul_add(axis.0, (y - stroke.gy1) * axis.1) / length).clamp(0.0, 1.0);
    let mut stops = stroke.offsets.iter().zip(&stroke.colors);
    let Some((mut offset, mut color)) = stops.next() else {
        return Rgba::default();
    };
    for (next_offset, next_color) in stops {
        if at <= *next_offset {
            let t = (at - offset) / (next_offset - offset).max(f32::EPSILON);
            let mix = |a: f32, b: f32| (b - a).mul_add(t, a);
            return Rgba {
                r: mix(color.r, next_color.r),
                g: mix(color.g, next_color.g),
                b: mix(color.b, next_color.b),
                a: mix(color.a, next_color.a),
            };
        }
        (offset, color) = (next_offset, next_color);
    }
    *color
}

fn rasterize(side: u32, progress: [f32; STROKES]) -> Option<Arc<RenderImage>> {
    let unit = MARK.view_size / side as f32;
    let width = usize::try_from(side).ok()?;
    let capsules: [Option<Capsule>; STROKES] = {
        let mut strokes = MARK.strokes.iter().zip(progress);
        std::array::from_fn(|_| {
            strokes
                .next()
                .and_then(|(stroke, progress)| Capsule::new(stroke, progress))
        })
    };
    let coverage =
        |distance: f32, stroke: f32| ((stroke / 2.0 - distance) / unit + 0.5).clamp(0.0, 1.0);
    let mut pixels = vec![0_u8; width * width * 4];
    for (row, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let y = (row as f32 + 0.5).mul_add(unit, MARK.view_y);
        for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column as f32 + 0.5).mul_add(unit, MARK.view_x);
            let distances = capsules
                .each_ref()
                .map(|capsule| capsule.as_ref().map_or(f32::MAX, |c| c.distance(x, y)));
            // Every backplate lies below every stroke. Premultiplied colour.
            let mut plate = 0.0_f32;
            for distance in distances {
                let over = coverage(distance, MARK.backplate_width) * MARK.backplate.a;
                plate = over.mul_add(1.0 - plate, plate);
            }
            if plate <= 0.0 {
                continue;
            }
            let mut out = [
                MARK.backplate.b * plate,
                MARK.backplate.g * plate,
                MARK.backplate.r * plate,
                plate,
            ];
            for (stroke, distance) in MARK.strokes.iter().zip(distances) {
                let over = coverage(distance, MARK.stroke_width);
                if over <= 0.0 {
                    continue;
                }
                let color = gradient(stroke, x, y);
                let over = over * color.a;
                for (channel, ink) in out.iter_mut().zip([color.b, color.g, color.r, 1.0]) {
                    *channel = ink.mul_add(over, *channel * (1.0 - over));
                }
            }
            // The scene samples images with straight alpha.
            let [.., alpha] = out;
            let [blue, green, red] = [out[0], out[1], out[2]].map(|channel| channel / alpha);
            for (byte, channel) in pixel.iter_mut().zip([blue, green, red, alpha]) {
                *byte = to_byte(channel);
            }
        }
    }
    let frame = ImageFrame::from_bgra(side, side, pixels, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "A clamped channel rounds into a byte"
)]
fn to_byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

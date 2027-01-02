//! The product mark as pixels, stroke by stroke and with light on it.
//!
//! Each stroke is a capsule with its own four-stop gradient, which the scene's
//! fills cannot express. The mark is small, so it is rasterized here for the
//! frames in which it moves, and kept as one image afterwards.

use std::{sync::Arc, time::Duration};

use gpui::{ImageFrame, RenderImage, Rgba};
use kr_ui::tokens::settings::{MarkStroke, ONBOARDING_MARK, OnboardingMarkTokens};

const MARK: &OnboardingMarkTokens = &ONBOARDING_MARK;
pub(crate) const STROKES: usize = MARK.strokes.len();

/// Light that moves over the mark. Positions run from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum MarkLight {
    #[default]
    None,
    /// A band that passes over the whole mark once.
    Sweep(f32),
    /// A pulse that runs down the stem and out along both arms.
    Run(f32),
}

impl MarkLight {
    /// How much of the light falls on a point of stroke `index`, which is
    /// `along` of its way.
    fn on(self, index: usize, along: f32, x: f32, y: f32) -> f32 {
        let (distance, width, strength) = match self {
            Self::None => return 0.0,
            Self::Sweep(at) => {
                let place = ((x - MARK.view_x).mul_add(0.8, (y - MARK.view_y) * 0.6))
                    / (MARK.view_size * 1.4);
                (place - at.mul_add(1.5, -0.25), 0.1, 0.62)
            }
            Self::Run(at) => {
                // Both arms leave the stem a little below its middle.
                let place = if index == 0 {
                    along * 0.82
                } else {
                    along.mul_add(0.55, 0.45)
                };
                (place - at.mul_add(1.6, -0.3), 0.13, 0.7)
            }
        };
        let near = distance / width;
        strength * (-near * near).exp()
    }
}

/// One frame of the mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MarkFrame {
    /// The share of each stroke that is drawn.
    pub(crate) drawn: [f32; STROKES],
    pub(crate) light: MarkLight,
    /// The shine of the product icon.
    pub(crate) glossy: bool,
}

/// A soft spot of the icon's shine on one stroke.
struct Gloss {
    stroke: usize,
    center: (f32, f32),
    radius: f32,
    inner: (Rgba, f32),
    middle: (f32, Rgba, f32),
}

const fn ink(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const WHITE: Rgba = ink(0xFF, 0xFF, 0xFF);

const GLOSS: [Gloss; 4] = [
    Gloss {
        stroke: 0,
        center: (310.0, 215.0),
        radius: 260.0,
        inner: (ink(0x8F, 0x9A, 0xFF), 0.55),
        middle: (0.42, ink(0x5D, 0x6F, 0xFF), 0.2),
    },
    Gloss {
        stroke: 1,
        center: (930.0, 930.0),
        radius: 220.0,
        inner: (ink(0xF4, 0xB2, 0xFF), 0.42),
        middle: (0.48, ink(0xDD, 0x6C, 0xFF), 0.14),
    },
    Gloss {
        stroke: 2,
        center: (901.0, 225.0),
        radius: 245.0,
        inner: (ink(0xE9, 0xFF, 0xFF), 0.72),
        middle: (0.4, ink(0x9F, 0xF8, 0xFF), 0.26),
    },
    Gloss {
        stroke: 2,
        center: (412.0, 680.0),
        radius: 170.0,
        inner: (ink(0x9C, 0xFF, 0xFF), 0.64),
        middle: (0.42, ink(0x61, 0xEA, 0xFF), 0.24),
    },
];

impl Gloss {
    /// The spot's colour at a point, with its opacity in the alpha.
    fn at(&self, x: f32, y: f32) -> Option<Rgba> {
        let reach = (x - self.center.0).hypot(y - self.center.1) / self.radius;
        if reach >= 1.0 {
            return None;
        }
        let (offset, middle, middle_opacity) = self.middle;
        let (inner, inner_opacity) = self.inner;
        Some(if reach < offset {
            blend(
                inner,
                middle,
                reach / offset,
                (inner_opacity, middle_opacity),
            )
        } else {
            blend(
                middle,
                WHITE,
                (reach - offset) / (1.0 - offset),
                (middle_opacity, 0.0),
            )
        })
    }
}

fn blend(from: Rgba, to: Rgba, t: f32, opacity: (f32, f32)) -> Rgba {
    let mix = |a: f32, b: f32| (b - a).mul_add(t, a);
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(opacity.0, opacity.1),
    }
}

/// A stroke cut to the share of its length drawn so far.
struct Capsule {
    start: (f32, f32),
    axis: (f32, f32),
    inverse_length_squared: f32,
    drawn: f32,
}

/// Where a point is beside a stroke.
#[derive(Clone, Copy)]
struct Beside {
    distance: f32,
    /// The share of the whole stroke before the nearest point of it.
    along: f32,
}

impl Capsule {
    fn new(stroke: &MarkStroke, drawn: f32) -> Option<Self> {
        if drawn <= 0.0 {
            return None;
        }
        let axis = (
            (stroke.x2 - stroke.x1) * drawn,
            (stroke.y2 - stroke.y1) * drawn,
        );
        let length = axis.0.mul_add(axis.0, axis.1 * axis.1);
        Some(Self {
            start: (stroke.x1, stroke.y1),
            axis,
            inverse_length_squared: if length > 0.0 { 1.0 / length } else { 0.0 },
            drawn,
        })
    }

    fn beside(&self, x: f32, y: f32) -> Beside {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        let along = (dx.mul_add(self.axis.0, dy * self.axis.1) * self.inverse_length_squared)
            .clamp(0.0, 1.0);
        Beside {
            distance: (self.axis.0.mul_add(-along, dx)).hypot(self.axis.1.mul_add(-along, dy)),
            along: along * self.drawn,
        }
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
            return blend(*color, *next_color, t, (color.a, next_color.a));
        }
        (offset, color) = (next_offset, next_color);
    }
    *color
}

/// Draws the mark as an image of `side` pixels.
pub(crate) fn rasterize_mark(side: u32, frame: MarkFrame) -> Option<Arc<RenderImage>> {
    let mut pixels = Vec::new();
    draw_mark(&mut pixels, side, frame);
    let frame = ImageFrame::from_bgra(side, side, pixels, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

/// Draws the mark into straight BGRA `pixels`, a square of `side`.
pub(crate) fn draw_mark(pixels: &mut Vec<u8>, side: u32, frame: MarkFrame) {
    let unit = MARK.view_size / side.max(1) as f32;
    let width = side as usize;
    pixels.clear();
    pixels.resize(width * width * 4, 0);
    if width == 0 {
        return;
    }
    let capsules: [Option<Capsule>; STROKES] = {
        let mut strokes = MARK.strokes.iter().zip(frame.drawn);
        std::array::from_fn(|_| {
            strokes
                .next()
                .and_then(|(stroke, drawn)| Capsule::new(stroke, drawn))
        })
    };
    let coverage =
        |distance: f32, stroke: f32| ((stroke / 2.0 - distance) / unit + 0.5).clamp(0.0, 1.0);
    for (row, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let y = (row as f32 + 0.5).mul_add(unit, MARK.view_y);
        for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column as f32 + 0.5).mul_add(unit, MARK.view_x);
            let places = capsules.each_ref().map(|capsule| {
                capsule.as_ref().map_or(
                    Beside {
                        distance: f32::MAX,
                        along: 0.0,
                    },
                    |capsule| capsule.beside(x, y),
                )
            });
            // Every backplate lies below every stroke. Premultiplied colour.
            let mut plate = 0.0_f32;
            for place in places {
                let over = coverage(place.distance, MARK.backplate_width) * MARK.backplate.a;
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
            for (index, (stroke, place)) in MARK.strokes.iter().zip(places).enumerate() {
                let covered = coverage(place.distance, MARK.stroke_width);
                if covered <= 0.0 {
                    continue;
                }
                let color = gradient(stroke, x, y);
                paint(&mut out, color, covered * color.a);
                if frame.glossy {
                    for spot in GLOSS.iter().filter(|spot| spot.stroke == index) {
                        if let Some(color) = spot.at(x, y) {
                            paint(&mut out, color, covered * color.a);
                        }
                    }
                }
                let light = frame.light.on(index, place.along, x, y);
                if light > 0.004 {
                    paint(&mut out, WHITE, covered * light);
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
}

/// Lays a colour over premultiplied blue, green, red and alpha.
fn paint(out: &mut [f32; 4], color: Rgba, over: f32) {
    for (channel, ink) in out.iter_mut().zip([color.b, color.g, color.r, 1.0]) {
        *channel = ink.mul_add(over, *channel * (1.0 - over));
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "A clamped channel rounds into a byte"
)]
fn to_byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

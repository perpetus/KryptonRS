//! The picture of a glass thumb over its track, drawn while the thumb is held
//! or still settling.
//!
//! The track beneath is two flat capsules, so what the lens shows is worked
//! out for each pixel and nothing has to be read back from the screen. Lengths
//! are device pixels. Colours are premultiplied until the last step.

use super::lens::Lens;
use crate::tokens::glass_controls::{GlassThumb, LIGHT_ANGLE, RIM_WIDTH};

pub(super) type Color = [f32; 4];

/// Share of luminance in each channel, as the web's saturation filter has it.
const LUMINANCE: [f32; 3] = [0.213, 0.715, 0.072];
/// Narrowest lit rim that still reads as a line.
const THINNEST_RIM: f32 = 1.5;
/// Turns a normal distribution's sigma into the logistic curve's scale.
const LOGISTIC: f32 = 1.702;

/// A rectangle whose shorter sides are half circles.
#[derive(Clone, Copy, Debug)]
pub(super) struct Capsule {
    pub center: (f32, f32),
    pub half: (f32, f32),
}

impl Capsule {
    pub(super) const fn new(left: f32, top: f32, width: f32, height: f32) -> Self {
        Self {
            center: (left + width / 2.0, top + height / 2.0),
            half: (width / 2.0, height / 2.0),
        }
    }

    /// Distance inside the edge at a point, and the way out from there.
    fn inside(&self, x: f32, y: f32) -> (f32, (f32, f32)) {
        let radius = self.half.0.min(self.half.1);
        let (spread_x, spread_y) = (self.half.0 - radius, self.half.1 - radius);
        let (x, y) = (x - self.center.0, y - self.center.1);
        let x = x - x.clamp(-spread_x, spread_x);
        let y = y - y.clamp(-spread_y, spread_y);
        let length = (x * x + y * y).sqrt();
        if length > 1e-4 {
            (radius - length, (x / length, y / length))
        } else {
            (radius, (0.0, 0.0))
        }
    }

    fn covers(&self, x: f32, y: f32) -> f32 {
        (self.inside(x, y).0 + 0.5).clamp(0.0, 1.0)
    }

    /// How much a blurred copy of the shape covers a point.
    fn blurred(&self, x: f32, y: f32, sigma: f32) -> f32 {
        let depth = self.inside(x, y).0;
        1.0 / (1.0 + (-LOGISTIC * depth / sigma).exp())
    }
}

/// A track with its filled part, and the thumb over it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scene {
    pub width: usize,
    pub height: usize,
    pub track: Capsule,
    pub track_color: Color,
    pub fill: Option<(Capsule, Color)>,
    pub thumb: Capsule,
    pub thumb_color: Color,
    /// How solid the thumb is.
    pub solid: f32,
    /// How far the thumb is held, 0 to 1.
    pub held: f32,
    pub strength: f32,
    /// Device pixels in one of the thumb's units, at its current size.
    pub unit: f32,
}

impl Scene {
    fn beneath(&self, x: f32, y: f32) -> Color {
        let track = scale(self.track_color, self.track.covers(x, y));
        match self.fill {
            Some((fill, color)) => over(scale(color, fill.covers(x, y)), track),
            None => track,
        }
    }

    /// What the lens shows at a point: four samples, since the bezel squeezes
    /// a wide stretch of the track into a few pixels.
    fn bent(&self, x: f32, y: f32, bezel: f32, lens: &Lens) -> Color {
        const OFFSETS: [(f32, f32); 4] =
            [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
        let mut sum = [0.0; 4];
        for (dx, dy) in OFFSETS {
            let (x, y) = (x + dx, y + dy);
            let (depth, out) = self.thumb.inside(x, y);
            let bend = lens.bend(depth.max(0.0) / bezel) * self.strength * self.unit;
            let sample = self.beneath(bend.mul_add(-out.0, x), bend.mul_add(-out.1, y));
            for (sum, sample) in sum.iter_mut().zip(sample) {
                *sum += sample / 4.0;
            }
        }
        sum
    }
}

/// Draws the scene as straight-alpha BGRA.
pub(super) fn draw(scene: &Scene, thumb: &GlassThumb, lens: &Lens) -> Vec<u8> {
    let unit = scene.unit;
    let bezel = thumb.bezel * unit;
    let rim = (RIM_WIDTH * unit).max(THINNEST_RIM) / 2.0;
    let shadow = Capsule {
        center: (
            scene.thumb.center.0,
            thumb.shadow_offset.mul_add(unit, scene.thumb.center.1),
        ),
        ..scene.thumb
    };
    let light = (LIGHT_ANGLE.cos(), -LIGHT_ANGLE.sin());
    let mut pixels = Vec::with_capacity(scene.width * scene.height * 4);
    let mut y = 0.5;
    for _ in 0..scene.height {
        let mut x = 0.5;
        for _ in 0..scene.width {
            let (depth, out) = scene.thumb.inside(x, y);
            let cover = (depth + 0.5).clamp(0.0, 1.0);
            let mut color = if cover < 1.0 {
                let shade = thumb.shadow_opacity * shadow.blurred(x, y, thumb.shadow_blur * unit);
                over([0.0, 0.0, 0.0, shade], scene.beneath(x, y))
            } else {
                [0.0; 4]
            };
            if cover > 0.0 {
                let mut glass = if depth < bezel {
                    scene.bent(x, y, bezel, lens)
                } else {
                    scene.beneath(x, y)
                };
                let lit = lit(depth, rim) * (out.0 * light.0 + out.1 * light.1).abs();
                if lit > 0.0 {
                    let share = lit * lit;
                    let vivid = saturate(glass, thumb.highlight_saturation);
                    glass = over(scale(vivid, share), glass);
                    let alpha = share * thumb.highlight;
                    glass = over([lit * alpha, lit * alpha, lit * alpha, alpha], glass);
                }
                glass = over(scale(scene.thumb_color, scene.solid), glass);
                if let Some(inner) = thumb.inner
                    && scene.held > 0.0
                {
                    let (dx, dy) = (inner.offset.0 * unit, inner.offset.1 * unit);
                    let blur = inner.blur * unit;
                    let alpha = inner.opacity * scene.held;
                    let bright = alpha * (1.0 - scene.thumb.blurred(x + dx, y + dy, blur));
                    glass = over([bright; 4], glass);
                    let dark = alpha * (1.0 - scene.thumb.blurred(x - dx, y - dy, blur));
                    glass = over([0.0, 0.0, 0.0, dark], glass);
                }
                for (color, glass) in color.iter_mut().zip(glass) {
                    *color += (glass - *color) * cover;
                }
            }
            pixels.extend_from_slice(&bytes(color));
            x += 1.0;
        }
        y += 1.0;
    }
    pixels
}

/// The rim's light: a rounded ridge whose crest lies `half` inside the edge.
fn lit(depth: f32, half: f32) -> f32 {
    let from_crest = 1.0 - depth.max(0.0) / half;
    from_crest.mul_add(-from_crest, 1.0).max(0.0).sqrt()
}

fn scale(color: Color, by: f32) -> Color {
    color.map(|channel| channel * by)
}

fn over(top: Color, bottom: Color) -> Color {
    let [red, green, blue, alpha] = top;
    let left = 1.0 - alpha;
    let [under_red, under_green, under_blue, under_alpha] = bottom;
    [
        under_red.mul_add(left, red),
        under_green.mul_add(left, green),
        under_blue.mul_add(left, blue),
        under_alpha.mul_add(left, alpha),
    ]
}

fn saturate(color: Color, amount: f32) -> Color {
    let [red, green, blue, alpha] = color;
    let grey = red * LUMINANCE[0] + green * LUMINANCE[1] + blue * LUMINANCE[2];
    let push = |channel: f32| (channel - grey).mul_add(amount, grey).clamp(0.0, alpha);
    [push(red), push(green), push(blue), alpha]
}

fn bytes(color: Color) -> [u8; 4] {
    let [red, green, blue, alpha] = color;
    if alpha <= 0.0 {
        return [0; 4];
    }
    [
        byte(blue / alpha),
        byte(green / alpha),
        byte(red / alpha),
        byte(alpha),
    ]
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float to integer cast saturates at the byte's range"
)]
fn byte(value: f32) -> u8 {
    value.mul_add(255.0, 0.5) as u8
}

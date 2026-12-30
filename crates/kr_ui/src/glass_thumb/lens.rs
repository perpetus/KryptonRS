//! How far each point of a thumb's bezel moves what lies beneath it.
//!
//! The optical model follows kube.io's article on liquid glass: a ray falls
//! straight onto the bezel, bends by Snell's law at the slope of the glass
//! there, and travels on to the glass's flat bottom.

use std::sync::LazyLock;

use crate::tokens::glass_controls::{BezelProfile, GlassThumb, SLIDER_THUMB, SWITCH_THUMB};

/// Points sampled across the bezel.
const SAMPLES: u16 = 128;
/// The share of a bend that shows. The article's filter stores a bend in one
/// colour channel, whose middle is no bend, so half of its range is left.
const SHOWN: f32 = 0.5;

pub(super) static SWITCH_LENS: LazyLock<Lens> = LazyLock::new(|| Lens::new(&SWITCH_THUMB));
pub(super) static SLIDER_LENS: LazyLock<Lens> = LazyLock::new(|| Lens::new(&SLIDER_THUMB));

/// The bend across a bezel, from its edge inwards, in the thumb's units. A
/// positive bend shows what lies further inside.
#[derive(Debug)]
pub(super) struct Lens {
    bends: Vec<f32>,
}

impl Lens {
    fn new(thumb: &GlassThumb) -> Self {
        let bends = (0..SAMPLES)
            .map(|sample| {
                let depth = f32::from(sample) / f32::from(SAMPLES);
                SHOWN * bend(thumb, depth)
            })
            .collect();
        Self { bends }
    }

    /// The bend at `depth`, 0 at the thumb's edge and 1 at the bezel's end.
    pub(super) fn bend(&self, depth: f32) -> f32 {
        if !(0.0..1.0).contains(&depth) {
            return 0.0;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "depth is within 0..1"
        )]
        let sample = (depth * f32::from(SAMPLES)) as usize;
        self.bends.get(sample).copied().unwrap_or(0.0)
    }
}

fn bend(thumb: &GlassThumb, depth: f32) -> f32 {
    const DELTA: f32 = 1e-4;
    let height = thumb.profile.height(depth);
    let slope = (thumb.profile.height(depth + DELTA) - height) / DELTA;
    let length = slope.hypot(1.0);
    let (normal_x, normal_y) = (-slope / length, -1.0 / length);
    let eta = thumb.refractive_index.recip();
    let inside = eta.mul_add(-(eta * normal_y.mul_add(-normal_y, 1.0)), 1.0);
    if inside < 0.0 {
        return 0.0;
    }
    let pull = eta.mul_add(normal_y, inside.sqrt());
    let (ray_x, ray_y) = (-pull * normal_x, pull.mul_add(-normal_y, eta));
    ray_x * (height.mul_add(thumb.bezel, thumb.thickness) / ray_y)
}

impl BezelProfile {
    fn height(self, depth: f32) -> f32 {
        match self {
            Self::Convex => squircle(depth),
            Self::Lip => {
                let dip = 1.1 - (1.0 - (1.0 - depth).powi(2)).max(0.0).sqrt();
                let blend = depth.powi(3) * depth.mul_add(depth.mul_add(6.0, -15.0), 10.0);
                squircle(2.0 * depth).mul_add(1.0 - blend, dip * blend)
            }
        }
    }
}

fn squircle(depth: f32) -> f32 {
    (1.0 - (1.0 - depth).powi(4)).max(0.0).sqrt().sqrt()
}

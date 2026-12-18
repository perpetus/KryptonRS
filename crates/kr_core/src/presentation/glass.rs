//! Refraction offsets shared by glass surface renderers.

use crate::model::glass::{GLASS_CURVE_SAMPLES, GlassCurve, GlassSurfaceProfile};

/// Precompute displacement along the bezel so the renderer can sample it
/// without repeating the refraction calculation.
#[must_use]
pub fn make_glass_curve(
    bezel: f32,
    thickness: f32,
    refractive_index: f32,
    displacement_limit: f32,
    profile: GlassSurfaceProfile,
) -> GlassCurve {
    let mut result = [0.0; GLASS_CURVE_SAMPLES];
    if !bezel.is_finite()
        || !thickness.is_finite()
        || !refractive_index.is_finite()
        || !displacement_limit.is_finite()
        || bezel <= 0.0
        || thickness < 0.0
        || refractive_index <= 1.0
        || displacement_limit <= 0.0
    {
        return result;
    }

    let eta = refractive_index.recip();
    for (index, sample) in result.iter_mut().enumerate() {
        let side = 1.0 - index as f32 / (GLASS_CURVE_SAMPLES - 1) as f32;
        let squared = side * side;
        let (height, nx, ny) = match profile {
            GlassSurfaceProfile::ConvexCircle => {
                let height = (1.0 - squared).max(0.0).sqrt();
                (height, -side, -height)
            }
            GlassSurfaceProfile::ConvexSquircle => {
                let height = (1.0 - squared * squared).max(0.0).sqrt().sqrt();
                // Normalize the derivative directly so the steep outer endpoint
                // stays finite without dividing by height.
                let horizontal = side * squared;
                let vertical = height * height * height;
                let length = horizontal.hypot(vertical);
                (height, -horizontal / length, -vertical / length)
            }
        };
        let q = eta * ny + (1.0 - eta * eta * (1.0 - ny * ny)).max(0.0).sqrt();
        let rx = -q * nx;
        let ry = eta - q * ny;
        *sample =
            (rx * (height * bezel + thickness) / ry.max(0.0001)).clamp(0.0, displacement_limit);
    }
    result
}

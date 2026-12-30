//! The glass thumb of switches and sliders.
//!
//! Optical lengths are in units of the thumb's drawing, `GlassThumb::width`
//! wide. A control scales them down to its track.

use gpui::{Pixels, Rgba, px};

use super::motion::SpringParams;
use crate::color::argb;

/// The glass's height over its bezel, from the edge inwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BezelProfile {
    /// Rises to a flat top: the thumb pulls its surroundings inwards.
    Convex,
    /// Rises, then dips to a lower middle: a raised rim around the thumb.
    Lip,
}

/// One kind of thumb: its shape, its optics and how it answers a press.
#[derive(Clone, Copy, Debug)]
pub struct GlassThumb {
    pub width: f32,
    pub height: f32,
    pub track_height: f32,
    /// The thumb's scale at rest and while it is held.
    pub rest_scale: f32,
    pub held_scale: f32,
    pub profile: BezelProfile,
    pub bezel: f32,
    pub thickness: f32,
    pub refractive_index: f32,
    /// How far the lens bends what lies beneath, at rest and while held.
    pub rest_strength: f32,
    pub held_strength: f32,
    /// How solid the thumb is while held. At rest it is opaque.
    pub held_solid: f32,
    pub highlight: f32,
    pub highlight_saturation: f32,
    pub shadow_offset: f32,
    /// Gaussian sigma of the shadow.
    pub shadow_blur: f32,
    pub shadow_opacity: f32,
    /// The soft shade inside a held thumb.
    pub inner: Option<InnerShade>,
}

/// A dark shade from the upper left and a light one from the lower right.
#[derive(Clone, Copy, Debug)]
pub struct InnerShade {
    pub offset: (f32, f32),
    pub blur: f32,
    pub opacity: f32,
}

pub const SWITCH_THUMB: GlassThumb = GlassThumb {
    width: 146.0,
    height: 92.0,
    track_height: 67.0,
    rest_scale: 0.65,
    held_scale: 0.9,
    profile: BezelProfile::Lip,
    bezel: 19.0,
    thickness: 47.0,
    refractive_index: 1.5,
    rest_strength: 0.4,
    held_strength: 0.9,
    held_solid: 0.1,
    highlight: 0.5,
    highlight_saturation: 6.0,
    shadow_offset: 4.0,
    shadow_blur: 11.0,
    shadow_opacity: 0.1,
    inner: Some(InnerShade {
        offset: (2.0, 7.0),
        blur: 12.0,
        opacity: 0.09,
    }),
};

pub const SLIDER_THUMB: GlassThumb = GlassThumb {
    width: 90.0,
    height: 60.0,
    track_height: 14.0,
    rest_scale: 0.6,
    held_scale: 1.0,
    profile: BezelProfile::Convex,
    bezel: 16.0,
    thickness: 80.0,
    refractive_index: 1.45,
    rest_strength: 0.4,
    held_strength: 0.9,
    held_solid: 0.1,
    highlight: 0.4,
    highlight_saturation: 7.0,
    shadow_offset: 3.0,
    shadow_blur: 7.0,
    shadow_opacity: 0.1,
    inner: None,
};

/// Direction of the light on the rim, in radians above the horizontal.
pub const LIGHT_ANGLE: f32 = std::f32::consts::FRAC_PI_3;
/// Width of the lit rim in the thumb's own units.
pub const RIM_WIDTH: f32 = 2.0;

/// Where the thumb goes, and the track's colour with it.
pub const TRAVEL_SPRING: SpringParams = SpringParams {
    damping_ratio: 1.265,
    period_ms: 198.7,
};
/// The thumb's size and how solid it is.
pub const HOLD_SPRING: SpringParams = SpringParams {
    damping_ratio: 0.894,
    period_ms: 140.5,
};
/// The lens gaining its strength, with a little overshoot.
pub const LENS_SPRING: SpringParams = SpringParams {
    damping_ratio: 0.5,
    period_ms: 628.3,
};

/// Length of a switch's track over its height.
pub const SWITCH_ASPECT: f32 = 160.0 / 67.0;
/// A drag past a switch's end moves the thumb this much less.
pub const SWITCH_OVERSHOOT: f32 = 22.0;
/// A press that travelled further than this is a drag, not a click.
pub const DRAG_THRESHOLD: Pixels = px(4.0);

pub const SWITCH_TRACK_OFF: Rgba = argb(0x7794_949F);
pub const SLIDER_TRACK: Rgba = argb(0x6689_898F);
pub const THUMB: Rgba = argb(0xFFFF_FFFF);

/// Track heights of the sliders that carry a glass thumb.
pub const ROW_SLIDER_TRACK: Pixels = px(7.0);
pub const COMPACT_SLIDER_TRACK: Pixels = px(6.0);
/// Height of the row that a compact slider sits in.
pub const COMPACT_SLIDER_HEIGHT: Pixels = px(28.0);

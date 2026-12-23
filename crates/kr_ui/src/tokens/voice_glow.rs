//! Shape and timing of the dictation light (`dictation.voiceGlow`).
//!
//! Geometry is in the pixels of a reference bar anchored to the bar's bottom
//! edge. It is fitted to the bar's width, and shrunk but never stretched to
//! its height. The colours are in [`super::search::VoiceGlowThemePalette`].

pub const LOBES: usize = 7;
pub const FRINGES: usize = 4;
pub const RAMPS: usize = 4;

pub const REFERENCE_WIDTH: f32 = 450.0;
pub const REFERENCE_HEIGHT: f32 = 84.0;

pub const FADE_IN_MS: f32 = 600.0;
pub const FADE_OUT_MS: f32 = 500.0;
/// Strength of the breath between words.
pub const IDLE: f32 = 0.23;
pub const BREATHE_MS: f32 = 5200.0;
pub const ATTACK_MS: f32 = 325.0;
pub const HOLD_MS: f32 = 450.0;
pub const RELEASE_MS: f32 = 2400.0;
/// Sideways flow of a full-strength pulse, in reference pixels per second.
pub const FLOW: f32 = 48.0;
pub const IDLE_FLOW: f32 = 5.5;
pub const SURGE_MS: f32 = 2600.0;
pub const SURGE_SECONDS: f32 = 1.6;
pub const WOBBLE_MS: f32 = 2760.0;
pub const WOBBLE_CYCLES: [f32; 2] = [4.0, 6.0];
pub const WOBBLE_DEPTH: [f32; 2] = [0.28, 0.4];
pub const WOBBLE_PHASE: [f32; 2] = [0.0, 2.0];

pub const BAND_LIFT_BASE: f32 = 0.6;
pub const BAND_LIFT_GAIN: f32 = 0.7;
pub const GLOW_FLOOR: f32 = 0.15;
pub const HEIGHT_FLOOR: f32 = 0.5;
pub const WIDTH_FLOOR: f32 = 0.85;
pub const BEND: f32 = 60.0;

pub const LOBE_X: [f32; LOBES] = [0.0, -36.0, 36.0, -72.0, 72.0, -108.0, 108.0];
pub const LOBE_WIDTH: [f32; LOBES] = [74.0, 54.0, 54.0, 48.0, 48.0, 42.0, 42.0];
pub const LOBE_HEIGHT: [f32; LOBES] = [46.0, 40.0, 40.0, 32.0, 32.0, 26.0, 26.0];
/// Which wobble lifts each lobe. Zero follows the voice alone.
pub const LOBE_BAND: [usize; LOBES] = [0, 1, 1, 2, 2, 1, 1];
pub const LOBE_SPACING: f32 = 0.85;
/// Width of the ring the lobes flow around: seven steps of 36 pixels.
pub const FLOW_SPAN: f32 = 7.0 * 36.0 * LOBE_SPACING;
pub const ENVELOPE_MARGIN: f32 = 4.0;
pub const GLOW_WIDTH: f32 = 0.65;
pub const GLOW_HEIGHT: f32 = 1.25;
pub const LOBE_FADE_POSITIONS: [f32; 2] = [0.0, 0.75];
pub const LOBE_FADE_OPACITY: [f32; 2] = [1.0, 0.0];
pub const RANGE_WIDTH: f32 = 0.75;
pub const RANGE_HEIGHT: f32 = 1.0;
pub const CEILING_HALF_WIDTH: f32 = 170.0;
pub const CEILING_HEIGHT: f32 = 64.0;

/// Soft light inside the bar.
pub mod inner {
    pub const WIDTH: f32 = 0.9;
    pub const HEIGHT: f32 = 0.9;
    pub const ALPHA: f32 = 0.46;
    pub const MASK_HALF_WIDTH: f32 = 170.0;
    pub const MASK_HEIGHT: f32 = 64.0;
    pub const MASK_POSITIONS: [f32; 4] = [0.0, 0.45, 0.85, 1.0];
    pub const MASK_OPACITY: [f32; 4] = [1.0, 0.5, 0.3, 0.0];
}

/// Wider light over the edge stroke.
pub mod bloom {
    pub const WIDTH: f32 = 1.15;
    pub const HEIGHT: f32 = 1.5;
    pub const RADIUS_GROWTH: f32 = 1.12;
    pub const FALLOFF_POSITIONS: [f32; 4] = [0.0, 0.4, 0.77, 1.0];
    pub const FALLOFF_OPACITY: [f32; 4] = [1.0, 0.66, 0.22, 0.0];
    pub const MASK_HALF_WIDTH: f32 = 200.0;
    pub const MASK_HEIGHT: f32 = 130.0;
    pub const MASK_POSITIONS: [f32; 3] = [0.0, 0.35, 1.0];
    pub const MASK_OPACITY: [f32; 3] = [1.0, 0.5, 0.0];
}

/// The lobes painted into the bar's own edge line.
pub mod stroke {
    pub const OFFSET_Y: f32 = 2.0;
    pub const LINE_WIDTH: f32 = 1.0;
    pub const MASK_HALF_WIDTH: f32 = 170.0;
    pub const MASK_MID: f32 = 0.45;
}

/// Bell-shaped ridge with split colour fringes.
pub mod band {
    use super::{FRINGES, RAMPS};

    pub const POSITION: f32 = 0.35;
    pub const CURVE: f32 = 1.75;
    pub const SPREAD: f32 = 0.87;
    pub const SKEW: f32 = 0.12;
    pub const OFFSET: f32 = -27.0;
    pub const APEX_CAP: f32 = 0.82;
    pub const SAMPLES: u16 = 56;
    pub const ALPHA_GAIN: f32 = 0.6;
    pub const WIDTH: f32 = 2.15;
    pub const THICKNESS_UNIT: f32 = 14.0;
    pub const LEVEL_THICKENING: f32 = 0.35;
    pub const ABERRATION: f32 = 0.89;
    pub const SPLIT_FLOOR: f32 = 0.35;
    pub const SPLIT_GAIN: f32 = 0.65;
    pub const SPLIT_BASE_Y: f32 = 4.0;
    pub const SPLIT_GAIN_Y: f32 = 12.0;
    pub const SPLIT_GAIN_X: f32 = 4.0;
    pub const FADE_STOP: f32 = 0.18;
    pub const RAMP_WIDTH: [f32; RAMPS] = [1.0, 0.72, 0.46, 0.22];
    pub const RAMP_OPACITY: [f32; RAMPS] = [0.16, 0.2, 0.26, 0.34];
    pub const FRINGE_OPACITY: [f32; FRINGES] = [1.0, 0.55, 1.0, 0.9];
    pub const FRINGE_SPLIT: [f32; FRINGES] = [1.0, 0.35, -1.0, 0.0];
    /// Composition blur radius of the halo.
    pub const HALO_BLUR: f32 = 11.3;
    pub const HALO_OPACITY: f32 = 0.6;
    /// Standard deviation of the blur over the stacked strokes.
    pub const BLUR: f32 = 3.76;
}

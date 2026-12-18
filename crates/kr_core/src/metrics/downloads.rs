//! Download arrival geometry and timings from the design tokens.

pub const ARRIVAL_SIZE: f32 = 30.0;
pub const ARRIVAL_DURATION_MS: f32 = 1000.0;
pub const ARRIVAL_STEPS: u16 = 60;
pub const ARRIVAL_HEIGHT_RATIO: f32 = 2.0;
pub const ARRIVAL_MAX_HEIGHT: f32 = 1200.0;
pub const ARRIVAL_CLEARANCE_RATIO: f32 = 0.8;
pub const ARRIVAL_SCALE_START: f32 = 0.5;
pub const ARRIVAL_SCALE_PEAK: f32 = 1.8;
pub const ARRIVAL_SCALE_END: f32 = 0.45;
pub const ARRIVAL_ROTATION_FOLLOW: f32 = 0.01;
pub const ARRIVAL_BOTTOM_INSET: f32 = 40.0;
pub const ARRIVAL_EASING: (f32, f32, f32, f32) = (0.37, 0.0, 0.63, 1.0);

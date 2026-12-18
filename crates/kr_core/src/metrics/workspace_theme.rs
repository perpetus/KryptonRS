//! Workspace theme defaults from KryptonUI's design tokens.

/// Initial opacity of a workspace theme.
pub const DEFAULT_OPACITY: f32 = 0.4;
/// Number of steps on the texture dial.
pub const TEXTURE_STEPS: usize = 16;
/// Lowest opacity allowed by the theme controls.
pub const MIN_OPACITY: f32 = 0.25;
/// Highest opacity allowed by the theme controls.
pub const MAX_OPACITY: f32 = 0.8;
/// Reference size of the colour dial in DIPs.
pub const COLOR_REFERENCE_SIZE: f32 = 358.0;
/// Colour dial padding in DIPs.
pub const COLOR_PADDING: f32 = 30.0;
/// Colour dial centre correction in DIPs.
pub const COLOR_OFFSET: f32 = 29.0;
/// Colour dial distance correction in DIPs.
pub const COLOR_DISTANCE_BIAS: f32 = 0.2;

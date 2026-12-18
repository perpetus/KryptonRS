//! Workspace gesture thresholds from the shared design tokens.

/// Horizontal displacement in DIPs before switching spaces.
pub const ACTIVATION_DELTA: f32 = 48.0;
/// Displacement in DIPs before checking axis dominance.
pub const AXIS_LOCK_DELTA: f32 = 8.0;
/// How much greater one axis must be before it dominates the other.
pub const AXIS_DOMINANCE: f32 = 1.5;

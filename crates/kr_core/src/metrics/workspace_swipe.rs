//! Workspace gesture thresholds from the shared design tokens.

/// Horizontal displacement in DIPs before switching spaces.
pub const ACTIVATION_DELTA: f32 = 48.0;
/// Displacement in DIPs before checking axis dominance.
pub const AXIS_LOCK_DELTA: f32 = 8.0;
/// How much greater one axis must be before it dominates the other.
pub const AXIS_DOMINANCE: f32 = 1.5;

/// The additive edge gesture only commits on release past this strip fraction.
pub const ADD_THRESHOLD: f32 = 0.8;
/// Maximum workspace strip translation in percent while revealing creation.
pub const ADD_STRIP_TRANSLATION: f32 = -25.0;
/// Distance the add badge travels into its container, as a fraction of its width.
pub const ADD_ENTRY_TRAVEL: f32 = 0.55;
/// Fraction of the add gesture at which the badge has finished its entry.
pub const ADD_ENTRY_PROGRESS: f32 = 0.75;

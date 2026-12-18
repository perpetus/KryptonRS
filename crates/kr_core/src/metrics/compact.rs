//! Compact reveal geometry in DIPs.

pub const CAPTION_HEIGHT: f32 = 34.0;
pub const TOOLBAR_HEIGHT: f32 = 38.0;
pub const TOP_REVEAL_TRIGGER: f32 = 6.0;
pub const TOP_HOVER_LEEWAY: f32 = 8.0;
pub const FLOAT_INSET: f32 = 8.0;
pub const NO_PADDING_FLOAT_INSET: f32 = 10.0;
pub const SHADOW_PADDING: f32 = 12.0;

/// Compact sidebar retract delay in milliseconds (`compact.sidebar_keep_hover_ms`).
pub const SIDEBAR_KEEP_HOVER_MS: u64 = 150;
/// Single-sidebar caption reveal delay in milliseconds (`compact.single_caption_keep_hover_ms`).
pub const SINGLE_CAPTION_KEEP_HOVER_MS: u64 = 200;
/// Horizontal compact toolbar leave delay inside edge margin (`compact.top_hover_leave_ms`).
pub const TOP_HOVER_LEAVE_MS: u64 = 150;
/// Horizontal compact toolbar leave delay outside window (`compact.top_window_leave_ms`).
pub const TOP_WINDOW_LEAVE_MS: u64 = 3000;
/// Edge reveal trigger thickness in DIPs (`compact.edge_distance`).
pub const EDGE_DISTANCE: f32 = 10.0;
/// Extra leeway along compact reveal edges in DIPs (`compact.edge_leeway`).
pub const EDGE_LEEWAY: f32 = 7.0;
/// Horizontal outside hold distance in DIPs (`compact.outside_horizontal`).
pub const OUTSIDE_HORIZONTAL: f32 = 200.0;
/// Vertical outside hold distance in DIPs (`compact.outside_vertical`).
pub const OUTSIDE_VERTICAL: f32 = 100.0;
/// Outside hover fallback delay in milliseconds (`compact.outside_fallback_ms`).
pub const OUTSIDE_FALLBACK_MS: u64 = 1000;

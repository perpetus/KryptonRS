//! Sizes of the chat beside a page, and of the one that fills a new tab.

/// The panel beside the page.
pub const PANEL_WIDTH: f32 = 400.0;
/// Below this width the panel doesn't open.
pub const MINIMUM_PANEL_WIDTH: f32 = 300.0;
/// The strip at its side that changes its width.
pub const EDGE_WIDTH: f32 = 8.0;
/// The row with the title and the chat's buttons.
pub const HEADER_HEIGHT: f32 = 44.0;
/// How much of the chat the question and its cards can take.
pub const MAXIMUM_FOOTER: f32 = 0.7;
/// Room that the answers keep.
pub const MINIMUM_TRANSCRIPT: f32 = 96.0;
/// The question's column in a chat that fills a tab.
pub const COLUMN_WIDTH: f32 = 760.0;
/// The space around the question.
pub const MARGIN: f32 = 12.0;
/// The parts under the answers before they were measured: an empty question
/// with its row of controls.
pub const FOOTER_HEIGHT: f32 = 108.0;

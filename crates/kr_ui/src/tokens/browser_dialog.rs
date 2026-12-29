//! The browser's own messages and questions.

use std::time::Duration;

use gpui::{Pixels, px};

/// How long a new dialog ignores its buttons, so a click or key meant for the
/// page doesn't answer it.
pub const INPUT_GUARD: Duration = Duration::from_millis(500);

pub const ICON_SIZE: Pixels = px(20.0);
/// Between a paragraph's heading and its text.
pub const HEADING_GAP: Pixels = px(2.0);
pub const COMMAND_ICON_SIZE: Pixels = px(16.0);

/// A dialog beside a control.
pub mod card {
    use gpui::{Pixels, px};

    pub const WIDTH: Pixels = px(360.0);
    pub const PADDING: Pixels = px(16.0);
    pub const GAP: Pixels = px(12.0);
}

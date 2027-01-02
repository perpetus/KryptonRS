//! The list of open tabs that a question can bring along, and the controls
//! that show the ones it does.

use gpui::{Pixels, px};

/// Sizes of the list. Its rows are like the ones of the model menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabPickerTokens {
    pub width: Pixels,
    /// Rows that show before the list scrolls.
    pub minimum_rows: usize,
    pub maximum_rows: usize,
    /// How much of a row the site's name can take.
    pub site_width: Pixels,
    /// Small tab buttons under the question before the rest are counted.
    pub shown_tabs: usize,
}

/// Default sizes.
pub const TAB_PICKER: TabPickerTokens = TabPickerTokens {
    width: px(380.0),
    minimum_rows: 3,
    maximum_rows: 8,
    site_width: px(130.0),
    shown_tabs: 3,
};

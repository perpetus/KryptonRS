//! The bar that searches the page, as the browser describes it.

use crate::core::{
    flags::{Flag, Flags},
    geometry::Rect,
};

/// How the text is matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FindOption {
    MatchCase = 1 << 0,
    WholeWord = 1 << 1,
    /// The text is a regular expression.
    Regex = 1 << 2,
    /// Only in the text the user had selected.
    InSelection = 1 << 3,
}

impl Flag for FindOption {
    fn bits(self) -> u32 {
        self as u32
    }
}

pub type FindOptions = Flags<FindOption>;

/// What the browser found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindResult {
    /// Nothing to report yet.
    #[default]
    None,
    Counted {
        matches: u32,
        /// From 1, or 0 while none of them is the active one.
        active: u32,
    },
    InvalidPattern,
    /// In the selection, but nothing was selected.
    NoSelection,
}

impl FindResult {
    /// Whether there is a match to go to.
    #[must_use]
    pub const fn has_matches(self) -> bool {
        matches!(self, Self::Counted { matches: 1.., .. })
    }
}

/// The open bar.
#[derive(Clone, Debug, PartialEq)]
pub struct FindBar {
    /// The page it belongs to.
    pub area: Rect,
    /// Where the active match is, which the bar mustn't cover.
    pub active_match: Rect,
    pub text: String,
    /// Changes when the browser replaces the text. Otherwise the field keeps
    /// what the user typed, which may be newer than `text`.
    pub text_serial: u64,
    /// Changes when the bar has to take the keyboard and select its text.
    pub focus_serial: u64,
    pub options: FindOptions,
    /// What this page can be searched with.
    pub supported: FindOptions,
    pub result: FindResult,
}

/// Text to look for, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindQuery {
    pub text: String,
    pub options: FindOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FindScroll {
    PageUp = 0,
    PageDown = 1,
    Start = 2,
    End = 3,
}

/// What the user did in the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindAction {
    /// The text or the options changed.
    Search(FindQuery),
    Next {
        query: FindQuery,
        /// Goes to the first match that isn't in view yet.
        skip_visible: bool,
    },
    Previous(FindQuery),
    /// Leaves the active match selected in the page.
    Close,
    /// Clicks the active match and closes the bar.
    Activate,
    Scroll(FindScroll),
    /// The bar got or lost the keyboard.
    Focus(bool),
    /// The bar can't be shown after all.
    Unavailable,
}

/// The bar's size and its distance to the page's edges and to a match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FindBarMetrics {
    pub width: f32,
    pub height: f32,
    pub margin: f32,
    pub match_gap: f32,
}

impl FindBar {
    /// Where the bar goes: the upper corner at the end of the page, unless the
    /// active match is under it. Then it moves beside the match, or below it.
    #[must_use]
    pub fn placed(&self, metrics: &FindBarMetrics, right_to_left: bool) -> Rect {
        let page = self.area.inset(metrics.margin);
        let width = metrics.width.min(page.width);
        let start = |x: f32| x.clamp(page.x, (page.right() - width).max(page.x));
        let bar = Rect {
            x: if right_to_left {
                page.x
            } else {
                page.right() - width
            },
            y: page.y,
            width,
            height: metrics.height,
        };
        let found = self.active_match;
        let gap = metrics.match_gap;
        let covers = !found.is_empty()
            && found.x < bar.right() + gap
            && found.right() > bar.x - gap
            && found.y < bar.bottom() + gap
            && found.bottom() > bar.y - gap;
        if !covers {
            return bar;
        }
        let beside = if right_to_left {
            found.right() + gap
        } else {
            found.x - gap - width
        };
        #[expect(clippy::float_cmp, reason = "clamping leaves a fitting value as it is")]
        if start(beside) == beside {
            return Rect { x: beside, ..bar };
        }
        let below = found.bottom() + gap;
        if below + metrics.height <= page.bottom() {
            Rect { y: below, ..bar }
        } else {
            bar
        }
    }
}

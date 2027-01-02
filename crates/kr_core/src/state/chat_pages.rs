//! The tabs that come along with the next question. The browser learns them
//! with the question, and only then.

use crate::core::ids::TabId;

/// Tabs that one question can bring, with the page on screen.
pub const PAGE_LIMIT: usize = 8;

/// Where a question is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatField {
    SearchBar,
    Chat,
}

/// The user's choices about those tabs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatPages {
    /// Added by hand, in that order.
    brought: Vec<TabId>,
    /// Pages that would come along while they're on screen.
    left_out: Vec<TabId>,
}

impl ChatPages {
    /// The page `shown` comes first, unless the user left it out.
    pub(crate) fn with(&self, shown: Option<TabId>) -> Vec<TabId> {
        let shown = shown.filter(|tab| !self.left_out.contains(tab));
        let others = self.brought.iter().copied();
        shown
            .into_iter()
            .chain(others.filter(|tab| Some(*tab) != shown))
            .take(PAGE_LIMIT)
            .collect()
    }

    pub(crate) fn bring(&mut self, tab: TabId) {
        self.left_out.retain(|row| *row != tab);
        if !self.brought.contains(&tab) {
            self.brought.push(tab);
        }
    }

    /// Takes `tab` out of the next questions. `shown` is the page on screen.
    pub(crate) fn leave_out(&mut self, tab: TabId, shown: Option<TabId>) {
        self.brought.retain(|row| *row != tab);
        if Some(tab) == shown && !self.left_out.contains(&tab) {
            self.left_out.push(tab);
        }
    }

    /// The chat knows the added tabs now. A page that the user left out stays
    /// out of the questions that follow.
    pub(crate) fn sent(&mut self) {
        self.brought.clear();
    }

    /// Starts over for another chat.
    pub(crate) fn reset(&mut self) {
        self.brought.clear();
        self.left_out.clear();
    }
}

use crate::core::ids::TabId;
use crate::model::{
    tab_switcher::{TAB_SWITCHER_PAGE_SIZE, TabSwitcherState},
    tabs::TabPreviewData,
};

/// The current passive tab preview and the browser request that feeds it.
#[derive(Debug, Default)]
pub struct TabPreviewState {
    pub tab: Option<TabId>,
    pub request: u32,
    pub data: TabPreviewData,
}

impl TabPreviewState {
    /// Makes a new tab preview request current.
    pub fn begin(&mut self, tab: TabId, request: u32) {
        *self = Self {
            tab: Some(tab),
            request,
            ..Self::default()
        };
    }

    /// Clears the preview and makes late replies obsolete.
    pub fn end(&mut self) -> bool {
        if self.tab.is_none() {
            return false;
        }
        *self = Self::default();
        true
    }

    /// Hides a preview whose browser tab was removed.
    pub fn forget_tab(&mut self, tab: TabId) -> bool {
        self.tab == Some(tab) && self.end()
    }

    /// Accepts a changed preview for the current tab and request only.
    pub fn set(&mut self, request: u32, tab: TabId, data: TabPreviewData) -> bool {
        if self.tab != Some(tab) || self.request != request || self.data == data {
            return false;
        }
        self.data = data;
        true
    }
}

/// Whether a reply was part of the current page and whether it changed the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherPreview {
    Unmatched,
    Unchanged,
    Changed,
}

impl TabSwitcherState {
    /// Returns whether a reply targets the current visible preview page.
    #[must_use]
    pub fn expects_preview(&self, request: u32, tab: TabId) -> bool {
        self.open
            && request == self.request
            && self
                .tabs
                .iter()
                .skip(self.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE)
                .take(TAB_SWITCHER_PAGE_SIZE)
                .any(|&id| id == tab)
    }

    /// Opens the switcher on a browser-provided candidate list.
    pub fn open(&mut self, tabs: Vec<TabId>, selected: usize) {
        let selected = selected.min(tabs.len().saturating_sub(1));
        *self = Self {
            open: !tabs.is_empty(),
            tabs,
            selected,
            ..Self::default()
        };
    }

    /// Moves selection cyclically through the entire candidate list.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "The in-memory item count fits i64 and the remainder is less than that count"
    )]
    pub fn move_selection(&mut self, delta: i32) {
        if self.open && !self.tabs.is_empty() {
            let count = self.tabs.len();
            let shift = i64::from(delta).rem_euclid(count as i64) as usize;
            let next = self.selected % count + shift;
            self.selected = if next >= count { next - count } else { next };
        }
    }

    /// Ends the switcher interaction.
    pub fn close(&mut self) {
        if self.open {
            *self = Self::default();
        }
    }

    /// Sets the browser request for the currently selected preview page.
    pub fn begin_page(&mut self, request: u32) {
        self.request = request;
        self.previews = Default::default();
    }

    /// Accepts a browser reply belonging to the visible page.
    pub fn set_preview(
        &mut self,
        request: u32,
        tab: TabId,
        data: TabPreviewData,
    ) -> SwitcherPreview {
        if !self.open || request != self.request {
            return SwitcherPreview::Unmatched;
        }
        let first = self.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE;
        let Some(tabs) = self.tabs.get(first..) else {
            return SwitcherPreview::Unmatched;
        };
        for (id, slot) in tabs.iter().zip(&mut self.previews) {
            if *id == tab {
                if *slot == data {
                    return SwitcherPreview::Unchanged;
                }
                *slot = data;
                return SwitcherPreview::Changed;
            }
        }
        SwitcherPreview::Unmatched
    }
}

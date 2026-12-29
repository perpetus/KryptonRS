//! The open find bar, and what the window has looked for before.

use crate::model::find_bar::{FindBar, FindOptions};

/// How many searches the bar remembers.
const REMEMBERED: usize = 50;

/// The searches of one window. They stay in memory and end with it.
#[derive(Debug, Default)]
pub struct FindHistory {
    /// The oldest first.
    entries: Vec<String>,
    /// The one in the field while the user goes through them.
    position: Option<usize>,
    /// What the field held before that.
    draft: String,
}

impl FindHistory {
    /// The search before the one in the field, which holds `current`.
    pub fn older(&mut self, current: &str) -> Option<&str> {
        let next = if let Some(position) = self.position {
            position.checked_sub(1)?
        } else {
            // The last search is what the field usually shows already.
            let newest = self.entries.iter().rposition(|entry| entry != current)?;
            current.clone_into(&mut self.draft);
            newest
        };
        self.position = Some(next);
        self.entries.get(next).map(String::as_str)
    }

    /// The search after the one in the field, or what the user had typed.
    pub fn newer(&mut self) -> Option<&str> {
        let next = self.position? + 1;
        if next < self.entries.len() {
            self.position = Some(next);
            return self.entries.get(next).map(String::as_str);
        }
        self.position = None;
        Some(&self.draft)
    }

    /// Ends going through the searches, because the user typed.
    pub const fn leave(&mut self) {
        self.position = None;
    }

    fn remember(&mut self, text: &str) {
        self.position = None;
        if text.is_empty() || self.entries.last().is_some_and(|entry| entry == text) {
            return;
        }
        self.entries.retain(|entry| entry != text);
        if self.entries.len() == REMEMBERED {
            self.entries.remove(0);
        }
        self.entries.push(text.to_owned());
    }
}

#[derive(Debug, Default)]
pub struct FindBarState {
    open: Option<FindBar>,
    history: FindHistory,
}

impl FindBarState {
    #[must_use]
    pub const fn open(&self) -> Option<&FindBar> {
        self.open.as_ref()
    }

    /// Returns false when nothing changed.
    pub(super) fn show(&mut self, bar: FindBar) -> bool {
        if self.open.as_ref() == Some(&bar) {
            return false;
        }
        self.open = Some(bar);
        true
    }

    pub(super) fn hide(&mut self) -> bool {
        self.history.leave();
        self.open.take().is_some()
    }

    /// Keeps the chosen options until the browser publishes the bar again.
    pub(super) fn choose(&mut self, options: FindOptions) -> bool {
        self.open
            .as_mut()
            .is_some_and(|bar| std::mem::replace(&mut bar.options, options) != options)
    }

    pub(super) fn remember(&mut self, text: &str) {
        self.history.remember(text);
    }

    pub(super) const fn history(&mut self) -> &mut FindHistory {
        &mut self.history
    }
}

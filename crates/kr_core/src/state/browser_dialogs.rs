//! The browser's open dialogs, and which of them are on screen.

use crate::core::ids::DialogId;
use crate::model::browser_dialog::{BrowserDialog, DialogAction, DialogControl, DialogPlacement};

/// The open dialogs, oldest first.
#[derive(Debug, Default)]
pub struct BrowserDialogsState {
    open: Vec<BrowserDialog>,
    revision: u64,
}

impl BrowserDialogsState {
    /// Changes with every dialog.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    #[must_use]
    pub fn find(&self, id: DialogId) -> Option<&BrowserDialog> {
        self.open.iter().find(|dialog| dialog.id == id)
    }

    /// The dialog that covers the page or the window. A question about the
    /// window comes before one about the page.
    #[must_use]
    pub fn covering(&self) -> Option<&BrowserDialog> {
        self.window_dialog()
            .or_else(|| self.newest(|placement| matches!(placement, DialogPlacement::Page(_))))
    }

    /// The dialog beside a control. A dialog over the whole window hides it.
    #[must_use]
    pub fn anchored(&self) -> Option<&BrowserDialog> {
        if self.window_dialog().is_some() {
            return None;
        }
        self.newest(|placement| matches!(placement, DialogPlacement::Anchored(_)))
    }

    fn window_dialog(&self) -> Option<&BrowserDialog> {
        self.newest(|placement| matches!(placement, DialogPlacement::Window))
    }

    fn newest(&self, matches: impl Fn(&DialogPlacement) -> bool) -> Option<&BrowserDialog> {
        self.open
            .iter()
            .rev()
            .find(|dialog| matches(&dialog.placement))
    }

    /// Opens `dialog`, or replaces the open one with its id. Returns whether it
    /// just opened, or `None` when nothing changed.
    pub(super) fn show(&mut self, mut dialog: BrowserDialog) -> Option<bool> {
        let updated = self.open.iter_mut().find(|open| open.id == dialog.id);
        let opened = updated.is_none();
        if let Some(open) = updated {
            dialog.follow(open);
            if *open == dialog {
                return None;
            }
            *open = dialog;
        } else {
            self.open.push(dialog);
        }
        self.revision += 1;
        Some(opened)
    }

    /// Returns false for a dialog that isn't open.
    pub(super) fn dismiss(&mut self, id: DialogId) -> bool {
        let before = self.open.len();
        self.open.retain(|dialog| dialog.id != id);
        let dismissed = self.open.len() != before;
        if dismissed {
            self.revision += 1;
        }
        dismissed
    }

    /// Keeps what the user entered in a field. Returns false for an action that
    /// enters nothing, or for a field that can't take it.
    pub(super) fn enter(&mut self, id: DialogId, action: &DialogAction) -> bool {
        let (DialogAction::SetChecked { field, .. }
        | DialogAction::Select { field, .. }
        | DialogAction::SetText { field, .. }) = action
        else {
            return false;
        };
        let Some(control) = self
            .open
            .iter_mut()
            .find(|dialog| dialog.id == id)
            .and_then(|dialog| dialog.fields.iter_mut().find(|row| row.id == *field))
            .filter(|row| row.enabled)
            .map(|row| &mut row.control)
        else {
            return false;
        };
        let entered = match (action, control) {
            (
                DialogAction::SetChecked { checked: now, .. },
                DialogControl::Checkbox { checked, .. },
            ) => std::mem::replace(checked, *now) != *now,
            (
                DialogAction::Select { option, .. },
                DialogControl::Choice {
                    options, selected, ..
                },
            ) if *option < options.len() => std::mem::replace(selected, *option) != *option,
            (DialogAction::SetText { text, .. }, DialogControl::Text { value, .. })
                if value != text =>
            {
                value.clone_from(text);
                true
            }
            _ => false,
        };
        if entered {
            self.revision += 1;
        }
        entered
    }
}

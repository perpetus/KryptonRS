//! A message or question from the browser, as it describes it.

use std::ops::Range;

use crate::core::{
    geometry::Rect,
    ids::{DialogId, ImageId},
};

/// Where a dialog goes and what it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DialogPlacement {
    /// A card beside this area, which the user may ignore.
    Anchored(Rect),
    /// Over the page in this area until it's answered.
    Page(Rect),
    /// Over the whole window until it's answered.
    Window,
}

/// How a dialog closes without one of its buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DialogDismissal {
    pub close_button: bool,
    pub escape: bool,
    pub outside_press: bool,
}

/// A styled part of a [`DialogText`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogSpan {
    /// Bytes on character boundaries.
    pub range: Range<usize>,
    pub emphasized: bool,
    pub link: bool,
    /// What a screen reader calls a link. Empty uses its text.
    pub accessible_name: String,
}

/// Text with emphasized parts and links.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogText {
    pub text: String,
    /// In order and without overlap.
    pub spans: Vec<DialogSpan>,
}

/// What one row of a dialog is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogControl {
    Paragraph {
        heading: String,
        text: DialogText,
        /// Quieter than the rest.
        secondary: bool,
    },
    Checkbox {
        label: DialogText,
        checked: bool,
    },
    Choice {
        label: String,
        options: Vec<String>,
        selected: usize,
    },
    Text {
        label: String,
        value: String,
    },
    /// Acts at once.
    Command {
        label: String,
        icon: Option<ImageId>,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogField {
    /// The same for as long as the dialog is open.
    pub id: u64,
    pub control: DialogControl,
    pub accessible_name: String,
    pub enabled: bool,
    /// Goes below the commands.
    pub footnote: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DialogButtonRole {
    Accept = 0,
    Cancel = 1,
    /// Set apart from the other two.
    Extra = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogButton {
    pub role: DialogButtonRole,
    pub label: String,
    pub accessible_name: String,
    pub enabled: bool,
    pub prominent: bool,
    /// Enter presses it.
    pub default: bool,
    /// Opens a page, so it looks like a link.
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDialog {
    pub id: DialogId,
    pub placement: DialogPlacement,
    pub dismissal: DialogDismissal,
    /// A screen reader reads the text as soon as the dialog opens.
    pub alert: bool,
    pub takes_focus: bool,
    /// Goes up each time the browser gives an open dialog the keyboard. The
    /// store counts them.
    pub focus_requests: u32,
    pub title: String,
    pub accessible_title: String,
    pub subtitle: String,
    pub icon: Option<ImageId>,
    pub fields: Vec<DialogField>,
    pub buttons: Vec<DialogButton>,
    /// The field that starts with the keyboard, instead of a button.
    pub initial_focus: Option<u64>,
}

impl BrowserDialog {
    #[must_use]
    pub fn button(&self, role: DialogButtonRole) -> Option<&DialogButton> {
        self.buttons.iter().find(|button| button.role == role)
    }

    /// The button that Enter presses.
    #[must_use]
    pub fn default_button(&self) -> Option<&DialogButton> {
        self.buttons
            .iter()
            .find(|button| button.default && button.enabled)
    }

    /// Where the keyboard starts without a field: on the button that Enter
    /// presses, or else on the one that leaves things as they are.
    #[must_use]
    pub fn first_button(&self) -> Option<&DialogButton> {
        let enabled = || self.buttons.iter().filter(|button| button.enabled);
        self.default_button()
            .or_else(|| enabled().find(|button| button.role == DialogButtonRole::Cancel))
            .or_else(|| enabled().next())
    }

    #[must_use]
    pub fn field(&self, id: u64) -> Option<&DialogField> {
        self.fields.iter().find(|field| field.id == id)
    }

    /// Whether the dialog has a field to type in.
    #[must_use]
    pub fn has_editor(&self) -> bool {
        self.fields
            .iter()
            .any(|field| matches!(field.control, DialogControl::Text { .. }))
    }

    /// Follows the open dialog that this one updates. The browser may have
    /// described it before it heard of the user's last answer, and it never
    /// changes one itself.
    pub(crate) fn follow(&mut self, open: &Self) {
        let regained = self.takes_focus && !open.takes_focus;
        self.focus_requests = open.focus_requests.wrapping_add(u32::from(regained));
        for field in &mut self.fields {
            let Some(open) = open.field(field.id) else {
                continue;
            };
            match (&mut field.control, &open.control) {
                (
                    DialogControl::Checkbox { checked, .. },
                    DialogControl::Checkbox { checked: now, .. },
                ) => *checked = *now,
                (
                    DialogControl::Choice {
                        options, selected, ..
                    },
                    DialogControl::Choice {
                        options: known,
                        selected: now,
                        ..
                    },
                ) if options == known => *selected = *now,
                (DialogControl::Text { value, .. }, DialogControl::Text { value: now, .. }) => {
                    value.clone_from(now);
                }
                _ => {}
            }
        }
    }

    /// Everything the dialog says besides its title.
    #[must_use]
    pub fn message(&self) -> String {
        let mut message = self.subtitle.clone();
        for field in &self.fields {
            let DialogControl::Paragraph { heading, text, .. } = &field.control else {
                continue;
            };
            for part in [heading, &text.text] {
                if !part.is_empty() {
                    if !message.is_empty() {
                        message.push('\n');
                    }
                    message.push_str(part);
                }
            }
        }
        message
    }
}

/// What the user did in a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogAction {
    Press(DialogButtonRole),
    /// The close button.
    Close,
    Escape,
    OutsidePress,
    SetChecked {
        field: u64,
        checked: bool,
    },
    Select {
        field: u64,
        option: usize,
    },
    SetText {
        field: u64,
        text: String,
    },
    Activate {
        field: u64,
    },
    OpenLink {
        field: u64,
        span: usize,
    },
    /// The dialog can't be shown here, so the browser shows its own.
    Unavailable,
}

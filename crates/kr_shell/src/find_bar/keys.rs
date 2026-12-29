//! The find bar's keys.

use gpui::{KeyDownEvent, Modifiers, SharedString};
use kr_core::model::find_bar::{FindOption, FindScroll};
use kr_i18n::t;

/// What a key does while the bar has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Next {
        skip_visible: bool,
    },
    Previous,
    /// Clicks the match that is in view.
    Activate,
    Toggle(FindOption),
    Older,
    Newer,
    Scroll(FindScroll),
}

const OPTION_KEYS: [(FindOption, &str); 4] = [
    (FindOption::MatchCase, "c"),
    (FindOption::WholeWord, "w"),
    (FindOption::Regex, "r"),
    (FindOption::InSelection, "l"),
];

/// Option alone types a character on a Mac.
const fn toggles(modifiers: Modifiers) -> bool {
    modifiers.alt
        && !modifiers.control
        && !modifiers.shift
        && modifiers.platform == cfg!(target_os = "macos")
}

/// A control's name with the keys that do the same.
pub(super) fn with_keys(name: &SharedString, keys: &str) -> SharedString {
    t!("find-bar-with-keys", name = name.as_ref(), keys = keys)
}

/// The keys that turn `option` on and off, as the user reads them.
pub(super) fn option_keys(option: FindOption) -> String {
    let key = OPTION_KEYS
        .iter()
        .find(|(known, _)| *known == option)
        .map_or("", |(_, key)| key)
        .to_uppercase();
    if cfg!(target_os = "macos") {
        format!("\u{2325}\u{2318}{key}")
    } else {
        format!("Alt+{key}")
    }
}

/// `in_field` tells whether the text field has the keyboard, and not a button.
pub(super) fn command(event: &KeyDownEvent, in_field: bool) -> Option<Command> {
    let modifiers = event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    if toggles(modifiers) {
        return OPTION_KEYS
            .iter()
            .find(|(_, known)| *known == key)
            .map(|(option, _)| Command::Toggle(*option))
            .or_else(|| (key == "enter").then_some(Command::Next { skip_visible: true }));
    }
    if key == "enter" && in_field {
        let jump = modifiers.control || modifiers.platform;
        return match (jump, modifiers.alt, modifiers.shift) {
            (true, false, false) => Some(Command::Activate),
            (false, false, true) => Some(Command::Previous),
            (false, false, false) => Some(Command::Next {
                skip_visible: false,
            }),
            _ => None,
        };
    }
    if modifiers.shift || modifiers.alt || modifiers.platform {
        return None;
    }
    let command = match (key, modifiers.control) {
        ("up", false) if in_field => Command::Older,
        ("down", false) if in_field => Command::Newer,
        ("pageup", false) => Command::Scroll(FindScroll::PageUp),
        ("pagedown", false) => Command::Scroll(FindScroll::PageDown),
        ("home", true) => Command::Scroll(FindScroll::Start),
        ("end", true) => Command::Scroll(FindScroll::End),
        _ => return None,
    };
    Some(command)
}

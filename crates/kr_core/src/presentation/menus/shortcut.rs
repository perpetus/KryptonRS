//! Display-only shortcut symbols. Dispatch and accessibility retain the host shortcut.

use crate::core::flags::{Flag, Flags};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Modifier {
    Primary = 1 << 0,
    Option = 1 << 1,
    Shift = 1 << 2,
    System = 1 << 3,
}

impl Flag for Modifier {
    fn bits(self) -> u32 {
        self as u32
    }
}

fn key_symbol(key: &str) -> &str {
    match key {
        "Backspace" => "\u{232b}",
        "Delete" | "Del" => "\u{2326}",
        "Enter" | "Return" => "\u{21a9}",
        "Escape" | "Esc" => "\u{238b}",
        "Tab" => "\u{21e5}",
        "Page Up" | "PgUp" => "\u{21de}",
        "Page Down" | "PgDn" => "\u{21df}",
        "Home" => "\u{2196}",
        "End" => "\u{2198}",
        "Left" => "\u{2190}",
        "Right" => "\u{2192}",
        "Up" => "\u{2191}",
        "Down" => "\u{2193}",
        _ => key,
    }
}

/// Convert recognized host shortcuts to the displayed modifier and key symbols.
/// Use the caller's buffer only when modifiers must be joined.
#[must_use]
pub fn menu_shortcut_symbols<'a>(shortcut: &'a str, out: &'a mut String) -> &'a str {
    let mut key = shortcut;
    let mut modifiers = Flags::EMPTY;
    while let Some((prefix, rest)) = key.split_once('+') {
        let modifier = match prefix {
            "Ctrl" | "Control" | "Cmd" | "Command" => Modifier::Primary,
            "Alt" | "Option" => Modifier::Option,
            "Shift" => Modifier::Shift,
            "Win" | "Windows" | "Super" => Modifier::System,
            // A plus key is the remaining key, rather than another separator.
            _ if matches!(key, "+" | "Num +") => break,
            _ => return shortcut,
        };
        modifiers.set(modifier, true);
        key = rest;
    }
    if key.is_empty() {
        return shortcut;
    }
    if modifiers.is_empty() {
        return key_symbol(key);
    }
    out.clear();
    for (modifier, symbol) in [
        (Modifier::System, '\u{229e}'),
        (Modifier::Option, '\u{2325}'),
        (Modifier::Shift, '\u{21e7}'),
        (Modifier::Primary, '\u{2318}'),
    ] {
        if modifiers.has(modifier) {
            out.push(symbol);
        }
    }
    out.push('\u{2009}');
    out.push_str(key_symbol(key));
    out
}

/// Plain-text mode keeps the host's localized accelerator label verbatim.
#[must_use]
pub fn menu_shortcut_label<'a>(shortcut: &'a str, symbols: bool, out: &'a mut String) -> &'a str {
    if symbols {
        menu_shortcut_symbols(shortcut, out)
    } else {
        shortcut
    }
}

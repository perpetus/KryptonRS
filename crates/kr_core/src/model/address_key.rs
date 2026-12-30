use crate::core::flags::{Flag, Flags};

/// Keys considered by the address suggestion list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AddressKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Tab,
    Escape,
    DeleteMatch,
    Control,
    /// Pressed at the start of the text, where it removes the site before it.
    Backspace,
}

/// Modifiers that change how the address field handles a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AddressModifier {
    Shift = 1 << 0,
    Control = 1 << 1,
}

impl Flag for AddressModifier {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The recipient for an address-field key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressKeyRoute {
    Address,
    Text,
    Browser,
}

/// Browser shortcuts take precedence over editor selection shortcuts.
#[must_use]
pub fn route_address_key(key: AddressKey, modifiers: Flags<AddressModifier>) -> AddressKeyRoute {
    if modifiers.has(AddressModifier::Control)
        && matches!(
            key,
            AddressKey::Tab | AddressKey::PageUp | AddressKey::PageDown | AddressKey::DeleteMatch
        )
    {
        return AddressKeyRoute::Browser;
    }
    if modifiers.has(AddressModifier::Shift)
        && matches!(
            key,
            AddressKey::Up | AddressKey::Down | AddressKey::PageUp | AddressKey::PageDown
        )
    {
        return AddressKeyRoute::Text;
    }
    AddressKeyRoute::Address
}

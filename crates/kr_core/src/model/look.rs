//! The desktop style that decides how the interface's controls are drawn.
//!
//! A look changes sizes, shapes, colours and type. Commands, focus and drags
//! are the same in every one, and every look works on every system.

use crate::metrics::look::{ChromeMetrics, GNOME, MACOS, PLASMA, WINDOWS};

/// The look a profile chose. The numbers are stored by the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum InterfaceLook {
    /// Match the desktop the browser runs on.
    #[default]
    System = 0,
    Windows = 1,
    MacOs = 2,
    Gnome = 3,
    Plasma = 4,
    /// A theme of the user's own. Until themes can be edited, it draws like
    /// [`Self::System`].
    Custom = 5,
}

impl InterfaceLook {
    /// Reads a stored number. One from a newer version means [`Self::System`].
    #[must_use]
    pub const fn from_stored(value: u32) -> Self {
        match value {
            1 => Self::Windows,
            2 => Self::MacOs,
            3 => Self::Gnome,
            4 => Self::Plasma,
            5 => Self::Custom,
            _ => Self::System,
        }
    }

    /// The look to draw, given the one that matches this desktop.
    #[must_use]
    pub const fn resolve(self, system: ResolvedLook) -> ResolvedLook {
        match self {
            Self::System | Self::Custom => system,
            Self::Windows => ResolvedLook::Windows,
            Self::MacOs => ResolvedLook::MacOs,
            Self::Gnome => ResolvedLook::Gnome,
            Self::Plasma => ResolvedLook::Plasma,
        }
    }
}

/// A look with its own measurements and colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResolvedLook {
    #[default]
    Windows,
    MacOs,
    Gnome,
    Plasma,
}

impl ResolvedLook {
    /// The sizes this look's layout uses.
    #[must_use]
    pub const fn metrics(self) -> &'static ChromeMetrics {
        match self {
            Self::Windows => &WINDOWS,
            Self::MacOs => &MACOS,
            Self::Gnome => &GNOME,
            Self::Plasma => &PLASMA,
        }
    }

    /// The look of a Linux desktop, from the colon-separated names in
    /// `XDG_CURRENT_DESKTOP`. Desktops without a look of their own use GNOME's.
    #[must_use]
    pub fn of_linux_desktop(names: &str) -> Self {
        if names
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("KDE"))
        {
            Self::Plasma
        } else {
            Self::Gnome
        }
    }
}

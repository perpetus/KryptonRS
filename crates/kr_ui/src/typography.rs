//! Interface, icon, shortcut, and emoji typography from KryptonUI's `type`,
//! `settings`, `appMenu`, `workspacePicker`, and `design/interface-fonts.json`
//! tokens.

use gpui::{Pixels, SharedString, px};

use crate::tokens::settings::SETTINGS;
#[cfg(windows)]
use crate::tokens::{menus::APP_MENU, workspace::WORKSPACE_PICKER};

/// Metadata for one bundled OFL interface font from `design/interface-fonts.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledFontSpec {
    pub name: &'static str,
    pub family: &'static str,
    pub runtime_path: &'static str,
    pub bytes: usize,
    pub sha256: &'static str,
}

/// The seven bundled OFL interface fonts from KryptonUI's
/// `design/interface-fonts.json`.
pub const BUNDLED_FONTS: [BundledFontSpec; 7] = [
    BundledFontSpec {
        name: "Inter",
        family: "Inter Variable",
        runtime_path: "fonts/inter/inter-variable.ttf",
        bytes: 879_708,
        sha256: "4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf",
    },
    BundledFontSpec {
        name: "Geist",
        family: "Geist",
        runtime_path: "fonts/geist/geist-variable.ttf",
        bytes: 169_056,
        sha256: "b34955a09f71d9ac4b67e54cedb1825d3d5264c7992dbbafa0802080d617e241",
    },
    BundledFontSpec {
        name: "IBM Plex Sans",
        family: "IBM Plex Sans Var",
        runtime_path: "fonts/ibm-plex-sans/ibm-plex-sans-variable.ttf",
        bytes: 537_852,
        sha256: "3ed3ea3b1b3854afdf3306e9ab60773ec03cd7466bf0017131c166d943408713",
    },
    BundledFontSpec {
        name: "Atkinson Hyperlegible Next",
        family: "Atkinson Hyperlegible Next",
        runtime_path: "fonts/atkinson-hyperlegible-next/atkinson-hyperlegible-next-variable.ttf",
        bytes: 114_552,
        sha256: "5a455d1cfa099b601ab70751bb9673e8fe1854dc4500c80e1a220d0d75e31745",
    },
    BundledFontSpec {
        name: "Plus Jakarta Sans",
        family: "Plus Jakarta Sans",
        runtime_path: "fonts/plus-jakarta-sans/plus-jakarta-sans-variable.ttf",
        bytes: 182_180,
        sha256: "3c9102733d96af218ea12aab89fd2c04a6d3c2bee9acf37057fc9b29139b451b",
    },
    BundledFontSpec {
        name: "DM Sans",
        family: "DM Sans",
        runtime_path: "fonts/dm-sans/dm-sans-variable.ttf",
        bytes: 252_888,
        sha256: "a023f465d2f26d8f56c6e3cac6aece08b7a66eb75b4d75eeef9df838c53c81f6",
    },
    BundledFontSpec {
        name: "Manrope",
        family: "Manrope",
        runtime_path: "fonts/manrope/manrope-variable.ttf",
        bytes: 164_700,
        sha256: "3ae11c49db0455a3cc33e37d380f20fdb8c7f8b41dc07625c177e3d87a9d6ae6",
    },
];

/// The interface, settings, icon, shortcut, and emoji fonts, plus Krypton's
/// base text sizes (`type` in `design/tokens.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct Typography {
    pub family: SharedString,
    pub settings_family: SharedString,
    pub icon_family: SharedString,
    pub shortcut_family: SharedString,
    pub emoji_family: SharedString,
    pub size: Pixels,
    pub size_small: Pixels,
    pub size_workspace: Pixels,
    pub size_large: Pixels,
}

impl Typography {
    /// Default Krypton typography tokens.
    #[must_use]
    pub fn krypton() -> Self {
        Self {
            family: SharedString::new_static(FAMILY),
            settings_family: SharedString::new_static(SETTINGS_FAMILY),
            icon_family: SharedString::new_static(crate::symbol_font::FAMILY),
            shortcut_family: SharedString::new_static(SHORTCUT_FAMILY),
            emoji_family: SharedString::new_static(EMOJI_FAMILY),
            size: px(14.0),
            size_small: px(12.0),
            size_workspace: px(13.0),
            size_large: px(16.0),
        }
    }

    /// Returns a copy with a custom interface font family applied to chrome and
    /// settings text, preserving icon and emoji families and, except on Linux, the
    /// shortcut family.
    #[must_use]
    pub fn with_interface_family(mut self, family: impl Into<SharedString>) -> Self {
        let family = family.into();
        self.family = family.clone();
        // Windows and macOS have a font of their own for shortcut symbols.
        if cfg!(target_os = "linux") {
            self.shortcut_family = family.clone();
        }
        self.settings_family = family;
        self
    }

    /// Scales a font size according to an optional user override (`font_size` in
    /// DIPs relative to `settings.bodySize = 16`), matching
    /// `NativeAppearance::State::ScaleFont`.
    #[must_use]
    pub fn scale_size(size: Pixels, override_size: Option<u32>) -> Pixels {
        let Some(target) = override_size.filter(|&v| v > 0) else {
            return size;
        };
        let body: f32 = SETTINGS.body_size.into();
        let base: f32 = size.into();
        px(base * (target as f32) / body)
    }
}

#[cfg(windows)]
const FAMILY: &str = "Segoe UI Variable Text";
#[cfg(not(windows))]
const FAMILY: &str = ".SystemUIFont";

#[cfg(windows)]
const SETTINGS_FAMILY: &str = SETTINGS.font_family;
#[cfg(not(windows))]
const SETTINGS_FAMILY: &str = ".SystemUIFont";

#[cfg(windows)]
const SHORTCUT_FAMILY: &str = APP_MENU.shortcut_family;
#[cfg(not(windows))]
const SHORTCUT_FAMILY: &str = ".SystemUIFont";

#[cfg(windows)]
const EMOJI_FAMILY: &str = WORKSPACE_PICKER.emoji_family;
#[cfg(target_os = "macos")]
const EMOJI_FAMILY: &str = "Apple Color Emoji";
#[cfg(not(any(windows, target_os = "macos")))]
const EMOJI_FAMILY: &str = "Noto Color Emoji";

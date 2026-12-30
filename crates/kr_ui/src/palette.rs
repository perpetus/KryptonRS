//! Core chrome palettes from KryptonUI's `light` and `dark` tokens, plus
//! derived chrome ink for light custom workspaces and high-contrast overrides.

use gpui::Rgba;

use crate::color::{argb, light_chrome_ink, opaque, with_opacity};
use crate::tokens::chrome::LIGHT_CHROME;
use crate::tokens::menus::APP_MENU;

/// System-supplied high-contrast and accent colours pushed from the platform
/// edge crate (or from the browser host in Stage 2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SystemColors {
    pub high_contrast: bool,
    /// Whether the OS allows transparency and related visual effects.
    pub advanced_effects: Option<bool>,
    /// Live glass was tried and can't be drawn here.
    pub glass_unavailable: bool,
    /// The OS asks programs to use less energy.
    pub energy_saver: bool,
    pub accent: Option<Rgba>,
    pub foreground: Option<Rgba>,
    pub background: Option<Rgba>,
    pub disabled_text: Option<Rgba>,
}

/// Core chrome colours from `light` and `dark` in `design/tokens.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub text: Rgba,
    pub text_muted: Rgba,
    pub icon: Rgba,
    pub workspace_icon: Rgba,
    pub tab_hover: Rgba,
    pub tab_active: Rgba,
    pub tab_active_shadow: Rgba,
    pub pill: Rgba,
    pub pill_hover: Rgba,
    pub button_hover: Rgba,
    pub button_pressed: Rgba,
    pub favorite: Rgba,
    pub favorite_hover: Rgba,
    pub favorite_selected_hover: Rgba,
    pub favorite_active_border: Rgba,
    pub separator: Rgba,
    pub tab_separator: Rgba,
    pub card_border: Rgba,
    pub card_shadow: Rgba,
    pub overlay: Rgba,
    pub overlay_border: Rgba,
    pub selection: Rgba,
    pub page_background: Rgba,
    pub gradient_base: Rgba,
    /// Alias of [`Self::gradient_base`] for the main window surface.
    pub window_background: Rgba,
    pub menu_disabled: Rgba,
    pub gradient_mix_top: f32,
    pub gradient_mix_bottom: f32,
}

impl Palette {
    /// Krypton dark-mode palette (`dark` in `design/tokens.json`).
    #[must_use]
    pub fn dark() -> Self {
        let text = argb(0xE6FF_FFFF);
        let gradient_base = argb(0xFF17_171A);
        Self {
            text,
            text_muted: argb(0x99FF_FFFF),
            icon: argb(0xA1FF_FFFF),
            workspace_icon: argb(0xFFFF_FFFF),
            tab_hover: argb(0x12E2_E2E2),
            tab_active: argb(0x33FF_FFFF),
            tab_active_shadow: argb(0x3300_0000),
            pill: argb(0x26FF_FFFF),
            pill_hover: argb(0x1AFF_FFFF),
            button_hover: argb(0x12FF_FFFF),
            button_pressed: argb(0x1AFF_FFFF),
            favorite: argb(0x26FF_FFFF),
            favorite_hover: argb(0x26FF_FFFF),
            favorite_selected_hover: argb(0x26FF_FFFF),
            favorite_active_border: argb(0x99FF_FFFF),
            separator: argb(0x26FF_FFFF),
            tab_separator: argb(0x1AFF_FFFF),
            card_border: argb(0x26FF_FFFF),
            card_shadow: argb(0x6600_0000),
            overlay: argb(0xFF1F_1F1F),
            overlay_border: argb(0x26FF_FFFF),
            selection: argb(0x1FFF_FFFF),
            page_background: argb(0xFF1B_1B1B),
            gradient_base,
            window_background: gradient_base,
            menu_disabled: with_opacity(text, APP_MENU.disabled_opacity),
            gradient_mix_top: 0.4,
            gradient_mix_bottom: 0.25,
        }
    }

    /// Krypton light-mode palette (`light` in `design/tokens.json`).
    #[must_use]
    pub fn light() -> Self {
        let text = argb(0xE600_0000);
        let gradient_base = argb(0xFFF0_F0F4);
        Self {
            text,
            text_muted: argb(0x9900_0000),
            icon: argb(0xA100_0000),
            workspace_icon: argb(0xFF00_0000),
            tab_hover: argb(0x1210_1010),
            tab_active: argb(0xD9FF_FFFF),
            tab_active_shadow: argb(0x1400_0000),
            pill: argb(0x1400_0000),
            pill_hover: argb(0x1400_0000),
            button_hover: argb(0x1210_1010),
            button_pressed: argb(0x1A10_1010),
            favorite: argb(0x1400_0000),
            favorite_hover: argb(0x40FF_FFFF),
            favorite_selected_hover: LIGHT_CHROME.essential_selected_hover,
            favorite_active_border: argb(0x0000_0000),
            separator: argb(0x2600_0000),
            tab_separator: argb(0x1A00_0000),
            card_border: argb(0x1A00_0000),
            card_shadow: argb(0x2900_0000),
            overlay: argb(0xFFF4_F4F4),
            overlay_border: argb(0x1A00_0000),
            selection: argb(0x1400_0000),
            page_background: argb(0xFFEB_EBEB),
            gradient_base,
            window_background: gradient_base,
            menu_disabled: with_opacity(text, APP_MENU.disabled_opacity),
            gradient_mix_top: 0.4,
            gradient_mix_bottom: 0.25,
        }
    }

    /// Applies Windows High-Contrast system colours, matching
    /// `Brushes::Apply` in `native_theme.cpp`.
    #[must_use]
    pub fn with_high_contrast(mut self, system: SystemColors) -> Self {
        let Some(foreground) = system.foreground else {
            return self;
        };
        let Some(background) = system.background else {
            return self;
        };
        let selected = system.accent.unwrap_or(foreground);
        let disabled = system
            .disabled_text
            .unwrap_or_else(|| with_opacity(foreground, APP_MENU.disabled_opacity));

        self.text = foreground;
        self.text_muted = foreground;
        self.icon = foreground;
        self.workspace_icon = foreground;
        self.pill = background;
        self.pill_hover = selected;
        self.tab_active = selected;
        self.tab_hover = selected;
        self.button_hover = selected;
        self.button_pressed = selected;
        self.favorite = background;
        self.favorite_hover = selected;
        self.favorite_selected_hover = selected;
        self.favorite_active_border = foreground;
        self.separator = foreground;
        self.tab_separator = foreground;
        self.card_border = foreground;
        self.overlay = background;
        self.overlay_border = foreground;
        self.selection = selected;
        self.gradient_base = background;
        self.window_background = background;
        self.menu_disabled = disabled;
        self
    }
}

/// Resolved foreground/icon/field colours for steady chrome over either the
/// default palette, a native window material, or a light custom workspace
/// theme (`native_theme.cpp:94-113`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeInk {
    pub text: Rgba,
    pub muted: Rgba,
    pub icon: Rgba,
    pub pill: Rgba,
}

impl ChromeInk {
    /// Standard chrome ink derived directly from `palette`.
    #[must_use]
    pub const fn from_palette(palette: &Palette) -> Self {
        Self {
            text: palette.text,
            muted: palette.text_muted,
            icon: palette.icon,
            pill: palette.pill,
        }
    }

    /// Chrome ink over a native window backdrop (Mica/MicaAlt/Acrylic), where
    /// secondary text and icons match primary foreground contrast.
    #[must_use]
    pub const fn for_native_material(palette: &Palette) -> Self {
        Self {
            text: palette.text,
            muted: palette.text,
            icon: palette.text,
            pill: palette.pill,
        }
    }

    /// Chrome ink over a light custom workspace theme, matching
    /// `LightChromeInk` in `native_theme.cpp:100-109`.
    #[must_use]
    pub fn for_light_workspace(workspace_opacity: f32, accent: Rgba) -> Self {
        let ink = light_chrome_ink(workspace_opacity, opaque(accent));
        let text = with_opacity(ink, LIGHT_CHROME.text_opacity);
        Self {
            text,
            muted: with_opacity(ink, LIGHT_CHROME.muted_opacity),
            icon: text,
            pill: with_opacity(ink, LIGHT_CHROME.element_opacity),
        }
    }
}

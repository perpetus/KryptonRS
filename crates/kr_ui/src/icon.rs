//! Multi-pack chrome icons, standalone SVGs, and two-tone accent overlays
//! (ported from `icon_view.cpp` and `icon_accent_win.cpp`).

use gpui::prelude::*;
use gpui::{
    App, IntoElement, Pixels, Radians, RenderOnce, Rgba, SharedString, Transformation, Window, div,
    px, svg,
};

use crate::assets::{IconPack, icon_pack_accent_path, icon_pack_asset_path};
use crate::color::{icon_accent, layer_over};
use crate::tokens::chrome::ICON_PACKS;
use crate::{ActiveTheme as _, Palette};

pub use crate::assets::IconRole;

/// Surface behind an icon, used to select its contrast-checked two-tone accent
/// (`IconSurface` in `icon_view.hpp`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconSurface {
    #[default]
    Chrome,
    Menu,
    Toolbar,
}

/// Whether an icon follows the user's selected pack or stays pinned to Fluent
/// (`IconArtwork` in `icon_view.hpp`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconArtwork {
    #[default]
    SelectedPack,
    FixedFluent,
}

/// Precomputed contrast-checked two-tone accent colours per [`IconSurface`]
/// (`icon_accent_win.cpp:27-74`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IconAccents {
    pub chrome: Option<Rgba>,
    pub menu: Option<Rgba>,
    pub toolbar: Option<Rgba>,
}

impl IconAccents {
    /// Derives contrast-checked accents for Chrome, Menu, and Toolbar surfaces
    /// (matching `IconSet::SetThemeAccent` in `icon_accent_win.cpp:27-52`).
    #[must_use]
    pub fn compute(
        control_accent: Rgba,
        chrome_floor: Rgba,
        menu_floor: Rgba,
        palette: &Palette,
        two_tone_enabled: bool,
        high_contrast: bool,
    ) -> Self {
        if !two_tone_enabled || high_contrast {
            return Self::default();
        }
        let min_contrast = ICON_PACKS.accent_contrast;
        let chrome_states = [
            chrome_floor,
            layer_over(chrome_floor, palette.button_hover),
            layer_over(chrome_floor, palette.button_pressed),
        ];
        let chrome = icon_accent(control_accent, &chrome_states, min_contrast);

        let menu_states = [
            menu_floor,
            layer_over(menu_floor, palette.button_hover),
            layer_over(menu_floor, palette.button_pressed),
        ];
        let menu = icon_accent(control_accent, &menu_states, min_contrast);

        Self {
            chrome,
            menu,
            toolbar: chrome,
        }
    }

    /// Recomputes the seamless-toolbar accent against a joined page background
    /// and its field/hover/pressed overlays (`icon_accent_win.cpp:54-74`).
    #[must_use]
    pub fn with_toolbar_background(
        mut self,
        control_accent: Rgba,
        background: Rgba,
        field_overlay: Rgba,
        hover_overlay: Rgba,
        pressed_overlay: Rgba,
    ) -> Self {
        if background.a <= 0.0 {
            self.toolbar = self.chrome;
            return self;
        }
        let field = layer_over(background, field_overlay);
        let states = [
            background,
            field,
            layer_over(background, hover_overlay),
            layer_over(background, pressed_overlay),
            layer_over(field, hover_overlay),
            layer_over(field, pressed_overlay),
        ];
        self.toolbar = icon_accent(control_accent, &states, ICON_PACKS.accent_contrast);
        self
    }

    /// Returns the accent colour for `surface`, if active.
    #[must_use]
    pub const fn for_surface(self, surface: IconSurface) -> Option<Rgba> {
        match surface {
            IconSurface::Chrome => self.chrome,
            IconSurface::Menu => self.menu,
            IconSurface::Toolbar => self.toolbar,
        }
    }
}

/// Source artwork an [`IconView`] or [`crate::IconButton`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Semantic chrome/menu icon resolved from the active [`IconPack`] (or
    /// Fluent fallback).
    Role(IconRole),
    /// Standalone embedded monochrome SVG under `assets/icons/<stem>.svg`.
    Standalone(&'static str),
    /// Shorthand for the dismiss/close icon role (kept for existing callers).
    Close,
}

impl Icon {
    /// Resolves the [`IconRole`] if this icon maps to a pack role.
    #[must_use]
    pub const fn as_role(self) -> Option<IconRole> {
        match self {
            Self::Role(role) => Some(role),
            Self::Close => Some(IconRole::Close),
            Self::Standalone(_) => None,
        }
    }

    /// Resolves the legacy glyph fallback for text-only contexts.
    #[must_use]
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Close | Self::Role(IconRole::Close) => {
                #[cfg(windows)]
                {
                    "\u{E711}"
                }
                #[cfg(not(windows))]
                {
                    "\u{00D7}"
                }
            }
            Self::Role(_) | Self::Standalone(_) => "",
        }
    }
}

impl From<IconRole> for Icon {
    fn from(role: IconRole) -> Self {
        Self::Role(role)
    }
}

/// Multi-pack vector icon with optional contrast-checked two-tone accent layer
/// (`icon_view.cpp:310-448`).
#[derive(IntoElement)]
pub struct IconView {
    icon: Icon,
    size: Pixels,
    color: Option<Rgba>,
    artwork: IconArtwork,
    pack_override: Option<IconPack>,
    surface: IconSurface,
    enabled: bool,
    two_tone_override: Option<bool>,
    rotation: Option<Radians>,
}

impl IconView {
    /// Creates a vector icon using the theme's active icon pack, icon size,
    /// and chrome text colour.
    #[must_use]
    pub fn new(icon: impl Into<Icon>) -> Self {
        Self {
            icon: icon.into(),
            size: px(16.0),
            color: None,
            artwork: IconArtwork::SelectedPack,
            pack_override: None,
            surface: IconSurface::Chrome,
            enabled: true,
            two_tone_override: None,
            rotation: None,
        }
    }

    /// Sets the square icon dimension in DIPs.
    #[must_use]
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Overrides the base foreground ink colour (defaults to `theme.chrome_ink.icon`).
    #[must_use]
    pub fn color(mut self, color: Rgba) -> Self {
        self.color = Some(color);
        self
    }

    /// Pins the icon to Fluent or follows the user's selected icon pack.
    #[must_use]
    pub fn artwork(mut self, artwork: IconArtwork) -> Self {
        self.artwork = artwork;
        self
    }

    /// Renders a specific [`IconPack`] regardless of the active theme (used in
    /// Settings icon-pack preview cards, `IconSet::PreviewPath`).
    #[must_use]
    pub fn pack(mut self, pack: IconPack) -> Self {
        self.pack_override = Some(pack);
        self
    }

    /// Selects the surface whose contrast-checked two-tone accent applies.
    #[must_use]
    pub fn surface(mut self, surface: IconSurface) -> Self {
        self.surface = surface;
        self
    }

    /// Hides the two-tone accent overlay when disabled (`icon_view.cpp:450-463`).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Explicitly enables or suppresses the two-tone accent overlay.
    #[must_use]
    pub fn two_tone(mut self, two_tone: bool) -> Self {
        self.two_tone_override = Some(two_tone);
        self
    }

    /// Rotates the icon around its centre without affecting layout.
    #[must_use]
    pub fn rotation(mut self, angle: Radians) -> Self {
        self.rotation = Some(angle);
        self
    }
}

impl RenderOnce for IconView {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let ink = self.color.unwrap_or(theme.chrome_ink.icon);
        let pack = match self.pack_override {
            Some(pack) => pack,
            None => match self.artwork {
                IconArtwork::SelectedPack => theme.customization.icon_pack,
                IconArtwork::FixedFluent => IconPack::Fluent,
            },
        };
        let allow_two_tone = self.two_tone_override.unwrap_or_else(|| {
            self.artwork == IconArtwork::SelectedPack
                && self.pack_override.is_none()
                && theme.customization.two_tone_icons
                && !theme.system.high_contrast
                && self.enabled
        });

        let (base_path, accent_path): (Option<SharedString>, Option<SharedString>) = match self.icon
        {
            Icon::Standalone(stem) => (Some(SharedString::from(format!("icons/{stem}.svg"))), None),
            Icon::Role(role) => (
                icon_pack_asset_path(pack, role.as_str()),
                if allow_two_tone {
                    icon_pack_accent_path(pack, role.as_str())
                } else {
                    None
                },
            ),
            Icon::Close => (icon_pack_asset_path(pack, IconRole::Close.as_str()), None),
        };

        let accent_color = if allow_two_tone {
            theme.icon_accents.for_surface(self.surface)
        } else {
            None
        };

        let size = self.size;
        let rotation = self.rotation;
        div()
            .relative()
            .flex_none()
            .size(size)
            .flex()
            .items_center()
            .justify_center()
            .when_some(base_path, |el, path| {
                el.child(
                    svg()
                        .path(path)
                        .size(size)
                        .text_color(ink)
                        .when_some(rotation, |s, angle| {
                            s.with_transformation(Transformation::rotate(angle))
                        }),
                )
            })
            .when_some(accent_path.zip(accent_color), |el, (path, accent)| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(path)
                                .size(size)
                                .text_color(accent)
                                .when_some(rotation, |s, angle| {
                                    s.with_transformation(Transformation::rotate(angle))
                                }),
                        ),
                )
            })
    }
}

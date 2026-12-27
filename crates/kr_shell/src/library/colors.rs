//! Ink, fills and accents shared by every Library view.

use gpui::{App, BoxShadow, Pixels, Rgba, point};
use kr_ui::{
    ActiveTheme as _,
    color::with_opacity,
    tokens::{library::LIBRARY, library_panel::LIBRARY_RAIL},
};

use crate::{
    ShellSession,
    chrome::{accent::accent_palette, backdrop::core_color_to_rgba},
};

/// Resolved Library colours. Fills are the panel's own ink at low opacity, so
/// they follow the Space theme. High contrast uses window colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LibraryColors {
    pub(crate) text: Rgba,
    pub(crate) pill: Rgba,
    pub(crate) pill_hover: Rgba,
    pub(crate) tab_hover: Rgba,
    pub(crate) tab_active: Rgba,
    /// The outline of the open section's tab, where the look has one.
    pub(crate) tab_outline: Option<Rgba>,
    pub(crate) outline: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) accent_text: Rgba,
    pub(crate) icon: Rgba,
    pub(crate) icon_fill: Rgba,
    pub(crate) badge: Rgba,
    pub(crate) toggle: Rgba,
    pub(crate) toggle_hover: Rgba,
    pub(crate) dark: bool,
    pub(crate) high_contrast: bool,
}

impl LibraryColors {
    pub(crate) fn resolve(session: &ShellSession, cx: &App) -> Self {
        let window = session.store().window().theme;
        let theme = cx.theme();
        let ink = theme.chrome_ink.text;
        let palette = accent_palette(window.accent, window.dark, ink, theme);
        if theme.system.high_contrast {
            let text = theme.palette.text;
            return Self {
                text,
                pill: theme.palette.pill,
                pill_hover: theme.palette.pill_hover,
                tab_hover: theme.palette.tab_hover,
                tab_active: theme.palette.tab_active,
                tab_outline: None,
                outline: text,
                accent: theme.accent,
                accent_text: theme.palette.page_background,
                icon: text,
                icon_fill: theme.palette.tab_active,
                badge: theme.palette.pill,
                toggle: theme.palette.pill,
                toggle_hover: theme.palette.pill_hover,
                dark: window.dark,
                high_contrast: true,
            };
        }
        let (tab_active, tab_outline) = match theme.row_selection() {
            (fill, Some(outline)) => (fill, Some(outline)),
            _ => (with_opacity(ink, LIBRARY.tab_active_alpha), None),
        };
        let (toggle, toggle_hover) = if window.dark {
            (LIBRARY_RAIL.toggle_dark, LIBRARY_RAIL.toggle_dark_hover)
        } else {
            (LIBRARY_RAIL.toggle_light, LIBRARY_RAIL.toggle_light_hover)
        };
        Self {
            text: ink,
            pill: with_opacity(ink, LIBRARY.pill_alpha),
            pill_hover: with_opacity(ink, LIBRARY.pill_hover_alpha),
            tab_hover: with_opacity(ink, LIBRARY.tab_hover_alpha),
            tab_active,
            tab_outline,
            outline: with_opacity(ink, LIBRARY_RAIL.toggle_border_alpha),
            accent: core_color_to_rgba(palette.accent),
            accent_text: core_color_to_rgba(palette.accent_text),
            icon: core_color_to_rgba(palette.icon),
            icon_fill: core_color_to_rgba(palette.icon_fill),
            badge: core_color_to_rgba(palette.badge),
            toggle,
            toggle_hover,
            dark: window.dark,
            high_contrast: false,
        }
    }
}

/// A shadow given in CSS terms. GPUI's blur is a Gaussian sigma, which is half
/// of a CSS blur radius.
pub(crate) fn css_shadow(
    color: Rgba,
    x: Pixels,
    y: Pixels,
    blur: Pixels,
    spread: Pixels,
) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.into(),
        offset: point(x, y),
        blur_radius: blur / 2.0,
        spread_radius: spread,
        inset: false,
    }]
}

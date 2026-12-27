//! Colours that cards, badges and buttons take from the accent.

use gpui::Rgba;
use kr_core::{
    core::color::Color,
    presentation::library::palette::{LibraryPalette, library_palette},
};
use kr_ui::Theme;

use super::backdrop::rgba_to_core_color;

/// The colours of the Space's `accent` over `text`. Krypton's look keeps the
/// accent in a readable range of lightness; the others fill with it as it is
/// and draw their cards like their popovers.
pub(crate) fn accent_palette(
    accent: Color,
    dark: bool,
    text: Rgba,
    theme: &Theme,
) -> LibraryPalette {
    let text = rgba_to_core_color(text);
    if theme.look_colors().is_none() {
        return library_palette(accent, dark, text);
    }
    let accent = rgba_to_core_color(theme.accent);
    LibraryPalette {
        accent,
        accent_text: rgba_to_core_color(theme.accent_ink()),
        opt_in: rgba_to_core_color(theme.palette.overlay),
        opt_in_border: rgba_to_core_color(theme.palette.overlay_border),
        ..library_palette(accent, dark, text)
    }
}

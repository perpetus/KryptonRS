//! Colours that cards, badges and buttons take from the accent.

use std::cell::RefCell;

use gpui::Rgba;
use kr_core::{
    core::color::Color,
    presentation::library::palette::{LibraryPalette, library_palette},
};
use kr_ui::Theme;

use super::backdrop::rgba_to_core_color;

/// An accent, whether the window is dark, and the text colour over it.
type Source = (Color, bool, Color);

/// Palettes kept: a few windows, each with its bar and its panels.
const KEPT: usize = 8;

thread_local! {
    /// Palettes worked out before. Views ask for theirs on every frame, and
    /// each one takes cube roots and powers.
    static PALETTES: RefCell<Vec<(Source, LibraryPalette)>> = const { RefCell::new(Vec::new()) };
}

/// [`library_palette`], worked out once per accent and text colour.
fn kept_palette(accent: Color, dark: bool, text: Color) -> LibraryPalette {
    let source = (accent, dark, text);
    PALETTES.with_borrow_mut(|kept| {
        if let Some((_, palette)) = kept.iter().find(|(from, _)| *from == source) {
            return *palette;
        }
        let palette = library_palette(accent, dark, text);
        if kept.len() == KEPT {
            kept.remove(0);
        }
        kept.push((source, palette));
        palette
    })
}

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
        return kept_palette(accent, dark, text);
    }
    let accent = rgba_to_core_color(theme.accent);
    LibraryPalette {
        accent,
        accent_text: rgba_to_core_color(theme.accent_ink()),
        opt_in: rgba_to_core_color(theme.palette.overlay),
        opt_in_border: rgba_to_core_color(theme.palette.overlay_border),
        ..kept_palette(accent, dark, text)
    }
}

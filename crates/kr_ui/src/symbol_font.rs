//! The icon font of systems that don't have Windows' own.
//!
//! Glyphs in the interface, Space icons and container icons are Windows symbol
//! code points. `krypton-symbols.ttf` draws them everywhere else, from the
//! Fluent System Icons (`tools/gen_symbol_font.py`).

use gpui::App;

#[cfg(not(windows))]
mod table;

/// The family that draws symbol code points.
#[cfg(windows)]
pub(crate) const FAMILY: &str = "Segoe Fluent Icons";
/// The family that draws symbol code points.
#[cfg(not(windows))]
pub(crate) const FAMILY: &str = "Krypton Symbols";

/// Makes [`FAMILY`] known to the text system where Krypton brings it along.
#[cfg(not(windows))]
pub(crate) fn register(cx: &App) {
    const FONT: &[u8] = include_bytes!("../assets/krypton-symbols.ttf");
    if let Err(error) = cx.text_system().add_fonts(vec![FONT.into()]) {
        log::error!("symbol font: {error:?}");
    }
}

/// Windows brings the font.
#[cfg(windows)]
pub(crate) const fn register(_: &App) {}

/// Whether an icon picker lists `symbol`. A symbol without a drawing of its
/// own is left out; one that is already chosen shows a plain circle.
#[cfg(not(windows))]
#[must_use]
pub fn offers_symbol(symbol: &str) -> bool {
    let mut chars = symbol.chars();
    match (chars.next(), chars.next()) {
        (Some(symbol), None) => table::OFFERED.binary_search(&symbol).is_ok(),
        _ => false,
    }
}

/// Whether an icon picker lists `symbol`. Windows' font draws all of them.
#[cfg(windows)]
#[must_use]
pub const fn offers_symbol(_: &str) -> bool {
    true
}

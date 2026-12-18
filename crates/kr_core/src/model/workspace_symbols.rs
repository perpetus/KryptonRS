/// The default workspace glyph stored by the browser.
pub const DEFAULT_WORKSPACE_SYMBOL: &str = "\u{E80F}";

mod catalog;

/// The searchable icon and emoji catalog in picker order.
#[must_use]
pub const fn workspace_symbols() -> &'static [WorkspaceSymbol] {
    catalog::WORKSPACE_SYMBOLS
}

/// A searchable catalog entry. The picker separates icon glyphs from emoji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    pub value: &'static str,
    pub label: &'static str,
    pub icon: bool,
}

/// Matches raw glyph bytes and folds ASCII in the catalog label.
#[must_use]
pub fn workspace_symbol_matches(symbol: &WorkspaceSymbol, query: &str) -> bool {
    query.is_empty()
        || symbol.value.contains(query)
        || symbol
            .label
            .as_bytes()
            .windows(query.len())
            .any(|window| window.eq_ignore_ascii_case(query.as_bytes()))
}

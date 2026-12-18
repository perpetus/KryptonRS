//! Library local search eligibility and query matching.

use crate::model::{library::LibrarySection, ui_text::library::LibraryText};

/// Local sections filter browser-published items without a history query.
#[must_use]
pub const fn library_has_local_search(section: LibrarySection) -> bool {
    matches!(
        section,
        LibrarySection::Media
            | LibrarySection::Downloads
            | LibrarySection::Boosts
            | LibrarySection::Routing
    )
}

/// The Spaces view has no search field.
#[must_use]
pub const fn library_search_placeholder(section: LibrarySection) -> Option<LibraryText> {
    Some(match section {
        LibrarySection::Downloads => LibraryText::LibrarySearchDownloads,
        LibrarySection::Boosts => LibraryText::LibrarySearchBoosts,
        LibrarySection::Routing => LibraryText::LibrarySearchRoutes,
        LibrarySection::History => LibraryText::LibrarySearchHistory,
        LibrarySection::Media => LibraryText::LibrarySearchMedia,
        LibrarySection::Spaces => return None,
    })
}

/// Library matches ASCII case without changing non-ASCII browser content.
#[must_use]
pub fn library_search_matches(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::{
    core::{
        flags::{Flag, Flags},
        ids::{ImageId, TabId},
    },
    model::agent::{ChatRow, ProviderMark},
};

/// Origin of an autocomplete suggestion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SuggestionKind {
    #[default]
    Url = 0,
    Search = 1,
    History = 2,
    Bookmark = 3,
    OpenTab = 4,
    Bang = 5,
    Command = 6,
}

/// Presentation identity for results whose ABI carries no stable host ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SuggestionKey(u64);

impl SuggestionKey {
    /// Derives the identity from the row's kind and text. Selection, image
    /// publication and match highlighting can change without replacing a row.
    #[must_use]
    pub fn of(row: &Suggestion) -> Self {
        let mut hash = DefaultHasher::new();
        (
            row.kind as u32,
            &row.contents,
            &row.description,
            row.tab_switch,
            row.tab,
            row.chat,
        )
            .hash(&mut hash);
        Self(hash.finish())
    }

    /// Numeric identity for stable element keys.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Presentation flags for a classified span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SuggestionTextStyle {
    Url = 1 << 0,
    Match = 1 << 1,
    Dim = 1 << 2,
    Toolbelt = 1 << 3,
}

impl Flag for SuggestionTextStyle {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A browser-provided change in style at the given offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SuggestionClassification {
    pub offset: u32,
    pub style: Flags<SuggestionTextStyle>,
}

/// A result in the browser's address autocomplete list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub is_default: bool,
    pub deletable: bool,
    pub contents: String,
    pub description: String,
    pub icon: Option<ImageId>,
    pub selected: bool,
    pub rich_image: bool,
    pub tab_switch: bool,
    /// Accepting it finishes the typed text and leaves the field open.
    pub completes: bool,
    /// While the row is selected, Tab starts a search on its site.
    pub tab_searches_site: bool,
    /// The open tab a local tab-search row selects.
    pub tab: Option<TabId>,
    /// What a local row under the chat field does.
    pub chat: Option<ChatRow>,
    /// The provider that a row connects.
    pub provider: Option<Box<ProviderMark>>,
    pub contents_class: Vec<SuggestionClassification>,
    pub description_class: Vec<SuggestionClassification>,
}

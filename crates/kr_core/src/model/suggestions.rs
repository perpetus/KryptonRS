use crate::core::{
    flags::{Flag, Flags},
    ids::ImageId,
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
    pub contents_class: Vec<SuggestionClassification>,
    pub description_class: Vec<SuggestionClassification>,
}

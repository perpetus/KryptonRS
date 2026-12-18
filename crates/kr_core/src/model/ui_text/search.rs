/// Messages for search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchText {
    SearchBarNormal,
    SearchBarFloatingOnType,
    SearchBarAlwaysFloating,
}

impl SearchText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::SearchBarNormal => "search-bar-normal",
            Self::SearchBarFloatingOnType => "search-bar-floating-on-type",
            Self::SearchBarAlwaysFloating => "search-bar-always-floating",
        }
    }
}

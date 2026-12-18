/// Messages for address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressText {
    Address,
    RemoveSuggestion,
    RemoveSuggestionTooltip,
}

impl AddressText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Address => "address-address",
            Self::RemoveSuggestion => "address-remove-suggestion",
            Self::RemoveSuggestionTooltip => "address-remove-suggestion-tooltip",
        }
    }
}

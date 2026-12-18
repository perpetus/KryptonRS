/// Messages for space creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceCreationText {
    SpaceCreationTitle,
    SpaceCreationDescription,
    SpaceCreationName,
    SpaceCreationSeed,
    SpaceCreationUnavailable,
    SpaceCreationDefault,
    SpaceCreationTheme,
    SpaceCreationAccent,
    SpaceCreationCreate,
    SpaceCreationFailed,
}

impl SpaceCreationText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::SpaceCreationTitle => "space-creation-title",
            Self::SpaceCreationDescription => "space-creation-description",
            Self::SpaceCreationName => "space-creation-name",
            Self::SpaceCreationSeed => "space-creation-seed",
            Self::SpaceCreationUnavailable => "space-creation-unavailable",
            Self::SpaceCreationDefault => "space-creation-default",
            Self::SpaceCreationTheme => "space-creation-theme",
            Self::SpaceCreationAccent => "space-creation-accent",
            Self::SpaceCreationCreate => "space-creation-create",
            Self::SpaceCreationFailed => "space-creation-failed",
        }
    }
}

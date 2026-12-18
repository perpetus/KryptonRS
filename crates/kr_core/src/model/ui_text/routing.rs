/// Messages for routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingText {
    RoutingNewTitle,
    RoutingEditTitle,
    RoutingWhen,
    RoutingDomain,
    RoutingContains,
    RoutingEquals,
    RoutingRegex,
    RoutingDestination,
    RoutingRecent,
    RoutingNewTabsOnly,
    RoutingEnabled,
    RoutingCancel,
    RoutingSave,
    RoutingAdd,
    RoutingInvalid,
}

impl RoutingText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::RoutingNewTitle => "routing-new-title",
            Self::RoutingEditTitle => "routing-edit-title",
            Self::RoutingWhen => "routing-when",
            Self::RoutingDomain => "routing-domain",
            Self::RoutingContains => "routing-contains",
            Self::RoutingEquals => "routing-equals",
            Self::RoutingRegex => "routing-regex",
            Self::RoutingDestination => "routing-destination",
            Self::RoutingRecent => "routing-recent",
            Self::RoutingNewTabsOnly => "routing-new-tabs-only",
            Self::RoutingEnabled => "routing-enabled",
            Self::RoutingCancel => "routing-cancel",
            Self::RoutingSave => "routing-save",
            Self::RoutingAdd => "routing-add",
            Self::RoutingInvalid => "routing-invalid",
        }
    }
}

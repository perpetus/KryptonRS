/// Messages for glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceText {
    GlancePromptTitle,
    GlancePromptDetail,
    GlancePromptKeep,
    GlancePromptTurnOff,
    GlancePromptDismiss,
}

impl GlanceText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::GlancePromptTitle => "glance-prompt-title",
            Self::GlancePromptDetail => "glance-prompt-detail",
            Self::GlancePromptKeep => "glance-prompt-keep",
            Self::GlancePromptTurnOff => "glance-prompt-turn-off",
            Self::GlancePromptDismiss => "glance-prompt-dismiss",
        }
    }
}

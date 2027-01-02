/// Messages for the assistant's page in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantText {
    Page,
    PageHelp,
    Use,
    UseHelp,
    Providers,
    ProvidersHelp,
    Permissions,
    PermissionsHelp,
    VisualAnswers,
    VisualAnswersHelp,
    SuggestPrompts,
    SuggestPromptsHelp,
    ProgramAccess,
    ProgramAccessHelp,
    SuggestHandOver,
    SuggestHandOverHelp,
    KeepChats,
    KeepChatsHelp,
    DeleteAfter,
    DeleteAfterHelp,
    DeleteChats,
    DeleteChatsHelp,
    NewTabStart,
    NewTabStartHelp,
}

impl AssistantText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Page => "assistant-page",
            Self::PageHelp => "assistant-page-help",
            Self::Use => "assistant-use",
            Self::UseHelp => "assistant-use-help",
            Self::Providers => "assistant-providers",
            Self::ProvidersHelp => "assistant-providers-help",
            Self::Permissions => "assistant-permissions",
            Self::PermissionsHelp => "assistant-permissions-help",
            Self::VisualAnswers => "assistant-visual-answers",
            Self::VisualAnswersHelp => "assistant-visual-answers-help",
            Self::SuggestPrompts => "assistant-suggest-prompts",
            Self::SuggestPromptsHelp => "assistant-suggest-prompts-help",
            Self::ProgramAccess => "assistant-program-access",
            Self::ProgramAccessHelp => "assistant-program-access-help",
            Self::SuggestHandOver => "assistant-suggest-hand-over",
            Self::SuggestHandOverHelp => "assistant-suggest-hand-over-help",
            Self::KeepChats => "assistant-keep-chats",
            Self::KeepChatsHelp => "assistant-keep-chats-help",
            Self::DeleteAfter => "assistant-delete-after",
            Self::DeleteAfterHelp => "assistant-delete-after-help",
            Self::DeleteChats => "assistant-delete-chats",
            Self::DeleteChatsHelp => "assistant-delete-chats-help",
            Self::NewTabStart => "assistant-new-tab-start",
            Self::NewTabStartHelp => "assistant-new-tab-start-help",
        }
    }
}

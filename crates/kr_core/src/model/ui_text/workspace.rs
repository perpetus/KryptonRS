/// Messages for workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceText {
    Workspace,
    SwitchWorkspace,
    WorkspaceMenu,
    WorkspaceEditor,
    WorkspaceName,
    WorkspaceGlyph,
    WorkspaceSave,
    WorkspaceDelete,
    WorkspaceCancel,
    WorkspaceNameRequired,
    WorkspaceChooseIcon,
    WorkspaceSearchIcons,
    WorkspaceIcons,
    WorkspaceEmoji,
    WorkspaceCustomEmoji,
    WorkspaceProfile,
    WorkspaceNewProfile,
    WorkspaceProfileName,
    WorkspaceProfileLocked,
    WorkspaceProfileUnavailable,
    WorkspaceRemoveIcon,
}

impl WorkspaceText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Workspace => "workspace-workspace",
            Self::SwitchWorkspace => "workspace-switch-workspace",
            Self::WorkspaceMenu => "workspace-menu",
            Self::WorkspaceEditor => "workspace-editor",
            Self::WorkspaceName => "workspace-name",
            Self::WorkspaceGlyph => "workspace-glyph",
            Self::WorkspaceSave => "workspace-save",
            Self::WorkspaceDelete => "workspace-delete",
            Self::WorkspaceCancel => "workspace-cancel",
            Self::WorkspaceNameRequired => "workspace-name-required",
            Self::WorkspaceChooseIcon => "workspace-choose-icon",
            Self::WorkspaceSearchIcons => "workspace-search-icons",
            Self::WorkspaceIcons => "workspace-icons",
            Self::WorkspaceEmoji => "workspace-emoji",
            Self::WorkspaceCustomEmoji => "workspace-custom-emoji",
            Self::WorkspaceProfile => "workspace-profile",
            Self::WorkspaceNewProfile => "workspace-new-profile",
            Self::WorkspaceProfileName => "workspace-profile-name",
            Self::WorkspaceProfileLocked => "workspace-profile-locked",
            Self::WorkspaceProfileUnavailable => "workspace-profile-unavailable",
            Self::WorkspaceRemoveIcon => "workspace-remove-icon",
        }
    }
}

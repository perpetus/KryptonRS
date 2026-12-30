//! Messages for sync, in Settings and in first-run setup.

use crate::model::sync::{SyncItem, SyncProblem};

/// Messages for sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncText {
    Help,
    TurnOn,
    TurnOnHelp,
    Items,
    ItemsHelp,
    ItemSettings,
    ItemSettingsHelp,
    ItemSpaces,
    ItemSpacesHelp,
    ItemEssentials,
    ItemEssentialsHelp,
    Folder,
    FolderHelp,
    Devices,
    DevicesHelp,
    RecoveryKey,
    RecoveryKeyHelp,
    ProblemFolderMissing,
    ProblemFolderDenied,
    ProblemKeyMistyped,
    ProblemKeyWrong,
    ProblemRemoved,
    ProblemDamaged,
    ProblemTooNew,
    ProblemFailed,
    ProblemFilesMissing,
}

impl SyncText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Help => "sync-help",
            Self::TurnOn => "sync-turn-on",
            Self::TurnOnHelp => "sync-turn-on-help",
            Self::Items => "sync-items",
            Self::ItemsHelp => "sync-items-help",
            Self::ItemSettings => "sync-item-settings",
            Self::ItemSettingsHelp => "sync-item-settings-help",
            Self::ItemSpaces => "sync-item-spaces",
            Self::ItemSpacesHelp => "sync-item-spaces-help",
            Self::ItemEssentials => "sync-item-essentials",
            Self::ItemEssentialsHelp => "sync-item-essentials-help",
            Self::Folder => "sync-folder",
            Self::FolderHelp => "sync-folder-help",
            Self::Devices => "sync-devices",
            Self::DevicesHelp => "sync-devices-help",
            Self::RecoveryKey => "sync-recovery-key",
            Self::RecoveryKeyHelp => "sync-recovery-key-help",
            Self::ProblemFolderMissing => "sync-problem-folder-missing",
            Self::ProblemFolderDenied => "sync-problem-folder-denied",
            Self::ProblemKeyMistyped => "sync-problem-key-mistyped",
            Self::ProblemKeyWrong => "sync-problem-key-wrong",
            Self::ProblemRemoved => "sync-problem-removed",
            Self::ProblemDamaged => "sync-problem-damaged",
            Self::ProblemTooNew => "sync-problem-too-new",
            Self::ProblemFailed => "sync-problem-failed",
            Self::ProblemFilesMissing => "sync-problem-files-missing",
        }
    }

    /// The name of a kind of data and what it covers.
    #[must_use]
    pub const fn item(item: SyncItem) -> [Self; 2] {
        match item {
            SyncItem::Settings => [Self::ItemSettings, Self::ItemSettingsHelp],
            SyncItem::Spaces => [Self::ItemSpaces, Self::ItemSpacesHelp],
            SyncItem::Essentials => [Self::ItemEssentials, Self::ItemEssentialsHelp],
        }
    }

    /// What went wrong, and what the user can do about it.
    #[must_use]
    pub const fn problem(problem: SyncProblem) -> Self {
        match problem {
            SyncProblem::FolderMissing => Self::ProblemFolderMissing,
            SyncProblem::FolderDenied => Self::ProblemFolderDenied,
            SyncProblem::KeyMistyped => Self::ProblemKeyMistyped,
            SyncProblem::KeyWrong => Self::ProblemKeyWrong,
            SyncProblem::Removed => Self::ProblemRemoved,
            SyncProblem::Damaged => Self::ProblemDamaged,
            SyncProblem::TooNew => Self::ProblemTooNew,
            SyncProblem::Failed => Self::ProblemFailed,
            SyncProblem::FilesMissing => Self::ProblemFilesMissing,
        }
    }
}

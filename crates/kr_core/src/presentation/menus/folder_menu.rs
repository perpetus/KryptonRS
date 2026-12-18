//! Folder menu rows and their provider or destination selection.

use crate::model::{
    folder::{Folder, FolderCommandKind, LiveFolderProvider},
    ui_text::{folders::FoldersText, sidebar::SidebarText},
};

/// The New Tab command shares the sidebar label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderMenuLabel {
    NewTab,
    Folder(FoldersText),
}

impl FolderMenuLabel {
    /// Message identifier resolved by the menu view.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::NewTab => SidebarText::NewTab.fluent_id(),
            Self::Folder(label) => label.fluent_id(),
        }
    }
}

/// Localized folder labels also used by the editor, in the source order.
pub const FOLDER_TEXT_KEYS: [FoldersText; 19] = {
    use FoldersText as Text;
    [
        Text::Folder,
        Text::NewFolder,
        Text::NewSubfolder,
        Text::RenameFolder,
        Text::UnpackFolder,
        Text::DeleteFolder,
        Text::MoveFolderToRoot,
        Text::SaveFolder,
        Text::FolderIcon,
        Text::MoveFolderWorkspace,
        Text::LiveFolderSettings,
        Text::RefreshLiveFolder,
        Text::RestoreLiveItems,
        Text::LiveFolderMenu,
        Text::MoveFolderMenu,
        Text::LiveFolderPullRequestsMenu,
        Text::LiveFolderIssuesMenu,
        Text::LiveFolderRssMenu,
        Text::LiveFolderSignIn,
    ]
};

/// Which submenu or top-level group contains a command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FolderMenuSection {
    #[default]
    Main,
    Live,
    Move,
}

/// A typed folder menu row with an optional generated workspace submenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderMenuItem {
    pub label: FolderMenuLabel,
    pub command: FolderCommandKind,
    pub enabled: bool,
    pub separator: bool,
    pub workspaces: bool,
    pub section: FolderMenuSection,
    pub live_provider: Option<LiveFolderProvider>,
}

const fn row(label: FolderMenuLabel, command: FolderCommandKind) -> FolderMenuItem {
    FolderMenuItem {
        label,
        command,
        enabled: true,
        separator: false,
        workspaces: false,
        section: FolderMenuSection::Main,
        live_provider: None,
    }
}

/// Present folder actions in the original order, including disabled ones.
#[must_use]
pub fn present_folder_menu(folder: &Folder, can_add_child: bool) -> [FolderMenuItem; 13] {
    use FolderCommandKind as Command;
    use FolderMenuLabel::Folder as Label;
    use FolderMenuSection::{Live, Move};
    use FoldersText as Text;

    let live = folder.live_kind != LiveFolderProvider::Off;
    let preset = |label, provider| FolderMenuItem {
        section: Live,
        live_provider: Some(provider),
        enabled: folder.live_supported,
        ..row(Label(label), Command::SetLive)
    };
    [
        row(FolderMenuLabel::NewTab, Command::NewTab),
        FolderMenuItem {
            enabled: can_add_child,
            ..row(Label(Text::NewSubfolder), Command::Create)
        },
        row(Label(Text::RenameFolder), Command::Rename),
        preset(
            Text::LiveFolderPullRequestsMenu,
            LiveFolderProvider::PullRequests,
        ),
        preset(Text::LiveFolderIssuesMenu, LiveFolderProvider::Issues),
        preset(Text::LiveFolderRssMenu, LiveFolderProvider::Rss),
        FolderMenuItem {
            section: Live,
            enabled: folder.live_supported,
            separator: true,
            ..row(Label(Text::LiveFolderSettings), Command::SetLive)
        },
        FolderMenuItem {
            section: Live,
            enabled: live,
            ..row(Label(Text::RefreshLiveFolder), Command::RefreshLive)
        },
        FolderMenuItem {
            section: Live,
            enabled: live,
            ..row(Label(Text::RestoreLiveItems), Command::RestoreLiveItems)
        },
        FolderMenuItem {
            section: Move,
            enabled: folder.parent.is_some(),
            ..row(Label(Text::MoveFolderToRoot), Command::Move)
        },
        FolderMenuItem {
            section: Move,
            workspaces: true,
            ..row(Label(Text::MoveFolderWorkspace), Command::Move)
        },
        FolderMenuItem {
            separator: true,
            ..row(Label(Text::UnpackFolder), Command::Unpack)
        },
        row(Label(Text::DeleteFolder), Command::Delete),
    ]
}

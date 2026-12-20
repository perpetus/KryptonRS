//! The live-folder submenu uses the host's current configuration and status.

use gpui::SharedString;
use kr_core::{
    model::folder::Folder,
    presentation::menus::live_folder::{
        LIVE_FOLDER_GITHUB_FILTERS, is_github_live_folder, present_live_folder_feedback,
    },
};
use kr_i18n::t;

use super::{geometry::FolderMenuLevel, rows::MenuRowAction};

#[derive(Clone, Copy)]
pub(super) enum LiveOption {
    Interval(u32),
    Filter(&'static str),
}

pub(super) struct LiveMenuRow {
    pub label: SharedString,
    pub content: LiveMenuContent,
}

pub(super) enum LiveMenuContent {
    Status,
    SignIn,
    Submenu(FolderMenuLevel),
    Option(LiveOption),
}

impl LiveMenuContent {
    pub(super) const fn action(&self, folder: &Folder) -> Option<MenuRowAction> {
        match self {
            Self::Option(option) => Some(MenuRowAction::LiveFolderOption(folder.id, *option)),
            Self::SignIn => Some(MenuRowAction::LiveFolderSignIn(folder.id)),
            Self::Status | Self::Submenu(_) => None,
        }
    }
}

pub(super) fn live_menu_rows(folder: &Folder, level: FolderMenuLevel) -> Vec<LiveMenuRow> {
    use kr_core::model::folder::LiveFolderProvider;
    match level {
        FolderMenuLevel::Live if folder.live_kind != LiveFolderProvider::Off => {
            let mut rows = Vec::with_capacity(4);
            let sign_in =
                kr_core::presentation::menus::live_folder::live_folder_needs_sign_in(folder);
            if let Some(status) = present_live_folder_feedback(folder) {
                rows.push(LiveMenuRow {
                    label: if sign_in {
                        t!("folders-live-folder-signed-out")
                    } else {
                        SharedString::from(status.text.to_owned())
                    },
                    content: LiveMenuContent::Status,
                });
            }
            if sign_in {
                rows.push(LiveMenuRow {
                    label: t!("folders-live-folder-sign-in"),
                    content: LiveMenuContent::SignIn,
                });
            }
            rows.push(LiveMenuRow {
                label: t!("folders-live-folder-interval"),
                content: LiveMenuContent::Submenu(FolderMenuLevel::LiveInterval),
            });
            if is_github_live_folder(folder.live_kind) {
                rows.push(LiveMenuRow {
                    label: t!("folders-live-folder-show"),
                    content: LiveMenuContent::Submenu(FolderMenuLevel::LiveFilter),
                });
            }
            rows
        }
        FolderMenuLevel::LiveInterval => [15, 30, 60, 120, 240, 480]
            .into_iter()
            .map(|minutes| LiveMenuRow {
                label: if minutes < 60 {
                    t!("folders-live-folder-interval-minutes", count = minutes)
                } else {
                    t!("folders-live-folder-interval-hours", count = minutes / 60)
                },
                content: LiveMenuContent::Option(LiveOption::Interval(minutes)),
            })
            .collect(),
        FolderMenuLevel::LiveFilter => LIVE_FOLDER_GITHUB_FILTERS
            .iter()
            .filter(|filter| {
                !filter.pulls_only || folder.live_kind == LiveFolderProvider::PullRequests
            })
            .map(|filter| LiveMenuRow {
                label: kr_i18n::text(filter.label.fluent_id()),
                content: LiveMenuContent::Option(LiveOption::Filter(filter.source)),
            })
            .collect(),
        FolderMenuLevel::Root
        | FolderMenuLevel::Move
        | FolderMenuLevel::MoveWorkspaces
        | FolderMenuLevel::Live => Vec::new(),
    }
}

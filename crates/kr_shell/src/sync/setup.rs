//! Turning sync on: the folder, and the key of the data it already has.

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div};
use kr_core::model::sync::{SyncAction, SyncNeed, SyncProblem, SyncStatus};
use kr_i18n::t;
use kr_ui::ActiveTheme as _;

use super::{
    FOLDER_ID,
    parts::{Button, Page, problem_text},
};
use crate::settings::control_style::SettingsControlFrame as _;

/// The row a problem is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject {
    Folder,
    Key,
    Sync,
}

const fn subject(problem: SyncProblem) -> Subject {
    match problem {
        SyncProblem::FolderMissing | SyncProblem::FolderDenied => Subject::Folder,
        SyncProblem::KeyMistyped | SyncProblem::KeyWrong => Subject::Key,
        SyncProblem::Removed
        | SyncProblem::Damaged
        | SyncProblem::TooNew
        | SyncProblem::Failed
        | SyncProblem::FilesMissing => Subject::Sync,
    }
}

impl Page<'_> {
    pub(super) fn setup_sections(&self) -> Vec<AnyElement> {
        let key = self.state.joins().then(|| self.key_row());
        let rows = [self.folder_choice()]
            .into_iter()
            .chain(key)
            .chain([self.turn_on_row()]);
        let first = if self.in_setup() {
            // The step has a title of its own.
            self.card(rows)
        } else {
            self.section(t!("sync-set-up"), rows)
        };
        vec![first, self.items_section()]
    }

    /// The problem the browser reported, on the row it belongs to. The key's row
    /// is there only when the folder has data.
    fn problem_with(&self, row: Subject) -> SharedString {
        let has_key_row = self.state.joins();
        self.state
            .problem
            .filter(|problem| {
                let subject = subject(*problem);
                if subject == Subject::Key && !has_key_row {
                    row == Subject::Sync
                } else {
                    row == subject
                }
            })
            .map_or_else(SharedString::default, problem_text)
    }

    fn folder_choice(&self) -> AnyElement {
        let folder = &self.state.folder;
        let (path, action) = if folder.is_empty() {
            (t!("sync-folder-help"), t!("sync-folder-choose"))
        } else {
            (folder.clone().into(), t!("sync-folder-change"))
        };
        let button = self.request(
            Button::new(FOLDER_ID, action, self.state.folder_editable()).named(t!("sync-folder")),
            SyncAction::ChooseFolder,
        );
        self.row(t!("sync-folder"))
            .description(path)
            .state(self.problem_with(Subject::Folder))
            .control(button)
            .into_any_element()
    }

    fn key_row(&self) -> AnyElement {
        let field = div()
            .w_full()
            .settings_field(&self.style)
            .flex()
            .items_center()
            .child(self.panel.key.clone());
        let row = self
            .row(t!("sync-recovery-key"))
            .description(t!("sync-key-enter-help"))
            .state(self.problem_with(Subject::Key));
        self.with_block(row, field)
    }

    /// A row with something as wide as the card under its words.
    pub(super) fn with_block(&self, row: impl IntoElement, block: impl IntoElement) -> AnyElement {
        div()
            .w_full()
            .child(row)
            .child(
                div()
                    .w_full()
                    .px(self.style.row_inset)
                    .pb(self.cx.theme().sizes.settings.row_padding)
                    .child(block),
            )
            .into_any_element()
    }

    fn turn_on_row(&self) -> AnyElement {
        let state = self.state;
        let typed = self.panel.key.read(self.cx).value();
        let need = state.need(typed);
        let problem = self.problem_with(Subject::Sync);
        let help = match need {
            Some(SyncNeed::Services) => t!("services-off"),
            Some(SyncNeed::Folder) => t!("sync-turn-on-needs-folder"),
            Some(SyncNeed::Items) => t!("sync-turn-on-needs-items"),
            Some(SyncNeed::RecoveryKey) => t!("sync-turn-on-needs-key"),
            None if state.joins() => t!("sync-turn-on-join-help"),
            None => t!("sync-turn-on-help"),
        };
        let label = if state.status == SyncStatus::SettingUp {
            t!("sync-turning-on")
        } else {
            t!("sync-turn-on-action")
        };
        let ready = state.turn_on(typed).is_some();
        let button = self.button(
            Button::new("sync-turn-on", label, ready)
                .named(t!("sync-turn-on"))
                .accent(),
            |panel, _, cx| panel.turn_on(cx),
        );
        self.row(t!("sync-turn-on"))
            .description(help)
            .state(problem)
            .control(button)
            .into_any_element()
    }
}

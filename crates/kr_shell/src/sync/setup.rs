//! Turning sync on: which step applies, and the folder with the key of the data
//! it already has.

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div};
use kr_core::model::sync::{
    SyncAction, SyncNeed, SyncProblem, SyncStatus,
    account::{AccountFlag, SetupStep, SyncMethod},
};
use kr_i18n::t;
use kr_ui::ActiveTheme as _;

use super::{
    FOLDER_ID, TURN_ON_ID,
    parts::{Button, Page, problem_text},
};
use crate::settings::control_style::SettingsControlFrame as _;

/// The row a problem is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    Folder,
    /// The key of the data in the folder.
    Key,
    Passkey,
    Google,
    Email,
    Words,
    /// Approval by another device.
    Device,
    /// None of the others.
    Sync,
}

impl Page<'_> {
    pub(super) fn setup_sections(&self) -> Vec<AnyElement> {
        let first = match self.state.setup_step() {
            SetupStep::Folder => {
                let rows = [self.folder_choice()]
                    .into_iter()
                    .chain(self.folder_steps());
                self.lead_section(t!("sync-set-up"), rows)
            }
            SetupStep::Choose => return self.choice_sections(),
            SetupStep::Elsewhere(method) => return vec![self.elsewhere_section(method)],
            SetupStep::Start => self.start_section(),
            SetupStep::Open => self.open_section(),
            SetupStep::Asked => return vec![self.asked_section()],
        };
        vec![first, self.items_section()]
    }

    /// The first section. In setup, the step has a title of its own.
    pub(super) fn lead_section(
        &self,
        heading: SharedString,
        rows: impl IntoIterator<Item = AnyElement>,
    ) -> AnyElement {
        if self.in_setup() {
            self.card(rows)
        } else {
            self.section(heading, rows)
        }
    }

    /// What is left to do once the user picked a folder.
    pub(super) fn folder_steps(&self) -> impl Iterator<Item = AnyElement> {
        let key = self.state.joins().then(|| self.key_row());
        key.into_iter().chain([self.turn_on_row()])
    }

    fn subject(&self, problem: SyncProblem) -> Subject {
        let step = self.state.setup_step();
        let subject = match problem {
            SyncProblem::FolderMissing | SyncProblem::FolderDenied => Subject::Folder,
            SyncProblem::KeyMistyped | SyncProblem::KeyWrong => {
                if self.panel.entering_words || step == SetupStep::Open {
                    Subject::Words
                } else {
                    Subject::Key
                }
            }
            SyncProblem::EmailMistyped | SyncProblem::EmailExpired => Subject::Email,
            SyncProblem::PasskeyUnusable => Subject::Passkey,
            SyncProblem::NotApproved => Subject::Device,
            SyncProblem::Removed
            | SyncProblem::Damaged
            | SyncProblem::TooNew
            | SyncProblem::Failed
            | SyncProblem::FilesMissing
            | SyncProblem::Offline
            | SyncProblem::SignInFailed
            | SyncProblem::TooManyTries => match self.state.method() {
                Some(SyncMethod::Passkey) => Subject::Passkey,
                Some(SyncMethod::Google) => Subject::Google,
                Some(SyncMethod::Email) => Subject::Email,
                Some(SyncMethod::Words) => Subject::Words,
                None => Subject::Sync,
            },
        };
        if self.has_row(step, subject) {
            subject
        } else {
            Subject::Sync
        }
    }

    /// Whether this step of setting up shows a row about `subject`.
    fn has_row(&self, step: SetupStep, subject: Subject) -> bool {
        let state = self.state;
        match (step, subject) {
            (_, Subject::Sync)
            | (SetupStep::Folder | SetupStep::Choose, Subject::Folder)
            | (SetupStep::Open, Subject::Words) => true,
            (SetupStep::Folder | SetupStep::Choose, Subject::Key) => state.joins(),
            (SetupStep::Choose, Subject::Passkey) => state.offers(SyncMethod::Passkey),
            (SetupStep::Choose, Subject::Google) => state.offers(SyncMethod::Google),
            (SetupStep::Choose, Subject::Email) => state.offers(SyncMethod::Email),
            (SetupStep::Choose, Subject::Words) => state.offers(SyncMethod::Words),
            (SetupStep::Open, Subject::Passkey) => state.account_has(AccountFlag::HasPasskey),
            (SetupStep::Open, Subject::Device) => state.account_has(AccountFlag::HasDevices),
            _ => false,
        }
    }

    /// The problem the browser reported, on the row it belongs to.
    pub(super) fn problem_with(&self, row: Subject) -> SharedString {
        self.state
            .problem
            .filter(|problem| self.subject(*problem) == row)
            .map_or_else(SharedString::default, |problem| {
                problem_text(problem, row == Subject::Words || self.state.uses_words())
            })
    }

    /// What stands in the way of turning sync on over the internet.
    pub(super) fn online_need(&self) -> Option<SharedString> {
        if self.state.services_off() {
            Some(t!("services-off"))
        } else if self.state.items.is_empty() {
            Some(t!("sync-turn-on-needs-items"))
        } else {
            None
        }
    }

    pub(super) fn turn_on_label(&self) -> SharedString {
        if self.state.status == SyncStatus::SettingUp {
            t!("sync-turning-on")
        } else {
            t!("sync-turn-on-action")
        }
    }

    pub(super) fn folder_choice(&self) -> AnyElement {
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
        let ready = state.turn_on(typed).is_some();
        let button = self.button(
            Button::new(TURN_ON_ID, self.turn_on_label(), ready)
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

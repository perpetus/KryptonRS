//! Choosing how to sync, and signing in.

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div};
use kr_core::model::sync::{
    SyncAction,
    account::{SetupStep, SyncMethod},
};
use kr_i18n::t;
use kr_ui::{SettingsRow, tokens::settings::SETTINGS};

use super::{
    DELETE_ID, GOOGLE_ID, PASSKEY_ID, Question, SIGN_IN_CANCEL_ID,
    parts::{Button, Page},
    setup::Subject,
};
use crate::settings::control_style::SettingsControlFrame as _;

impl Page<'_> {
    /// Every way to sync that this browser offers.
    pub(super) fn choice_sections(&self) -> Vec<AnyElement> {
        let state = self.state;
        let notice = if state.services_off() {
            t!("services-off")
        } else if state.folder.is_empty() {
            self.problem_with(Subject::Sync)
        } else {
            SharedString::default()
        };
        let notice = (!notice.is_empty()).then(|| self.row(notice).into_any_element());
        let accounts = [
            (SyncMethod::Passkey, Self::passkey_row as fn(&Self) -> _),
            (SyncMethod::Google, Self::google_row),
            (SyncMethod::Email, Self::email_row),
        ];
        let accounts: Vec<_> = notice
            .into_iter()
            .chain(
                accounts
                    .into_iter()
                    .filter(|(method, _)| state.offers(*method))
                    .map(|(_, row)| row(self)),
            )
            .collect();
        let accounts =
            (!accounts.is_empty()).then(|| self.lead_section(t!("sync-sign-in"), accounts));
        let words = state.offers(SyncMethod::Words).then(|| self.words_choice());
        let mut others: Vec<_> = words.into_iter().chain([self.folder_choice()]).collect();
        if !state.folder.is_empty() {
            others.extend(self.folder_steps());
        }
        accounts
            .into_iter()
            .chain([
                self.section(t!("sync-without-account"), others),
                self.items_section(),
            ])
            .collect()
    }

    fn passkey_row(&self) -> AnyElement {
        let button = Button::new(
            PASSKEY_ID,
            t!("sync-passkey-action"),
            self.state.can_sign_in(),
        );
        self.row(t!("sync-passkey"))
            .description(t!("sync-passkey-help"))
            .state(self.problem_with(Subject::Passkey))
            .control(self.request(button.accent(), SyncAction::SignInWithPasskey))
            .into_any_element()
    }

    fn google_row(&self) -> AnyElement {
        let button = Button::new(
            GOOGLE_ID,
            t!("sync-google-action"),
            self.state.can_sign_in(),
        );
        self.row(t!("sync-google"))
            .description(t!("sync-google-help"))
            .state(self.problem_with(Subject::Google))
            .control(self.request(
                button.named(t!("sync-google-label")),
                SyncAction::SignInWithGoogle,
            ))
            .into_any_element()
    }

    fn email_row(&self) -> AnyElement {
        let typed = self.panel.email.read(self.cx).value();
        let ready = self.state.sign_in_with_email(typed).is_some();
        let send = self.button(
            Button::new("sync-email-send", t!("sync-email-action"), ready),
            |panel, _, cx| panel.send_link(cx),
        );
        let field = div()
            .flex_1()
            .settings_field(&self.style)
            .flex()
            .items_center()
            .child(self.panel.email.clone());
        let row = self
            .row(t!("sync-email"))
            .description(t!("sync-email-help"))
            .state(self.problem_with(Subject::Email));
        let line = div()
            .w_full()
            .flex()
            .items_center()
            .gap(SETTINGS.row_gap)
            .child(field)
            .child(send);
        self.with_block(row, line)
    }

    /// The user goes on in another window, a tab or their mail.
    pub(super) fn elsewhere_section(&self, method: SyncMethod) -> AnyElement {
        let name = self.account_name();
        let (title, help) = match method {
            SyncMethod::Passkey => (t!("sync-passkey-open"), t!("sync-passkey-open-help")),
            SyncMethod::Google => (t!("sync-google-open"), t!("sync-google-open-help")),
            SyncMethod::Email | SyncMethod::Words if name.is_empty() => {
                (t!("sync-email-sent"), t!("sync-email-sent-help"))
            }
            SyncMethod::Email | SyncMethod::Words => (
                t!("sync-email-sent"),
                t!("sync-email-sent-to", name = name.to_string()),
            ),
        };
        let is_email = method == SyncMethod::Email;
        let again = is_email.then(|| {
            let address = if name.is_empty() {
                self.panel.email.read(self.cx).value()
            } else {
                name.as_ref()
            };
            let action = self.state.sign_in_with_email(address);
            let button = Button::new("sync-email-again", t!("sync-email-again"), action.is_some());
            self.request(button, action.unwrap_or(SyncAction::CancelSignIn))
        });
        let cancel = if is_email {
            t!("sync-email-other")
        } else {
            t!("sync-cancel")
        };
        let cancel = self.request(
            Button::new(SIGN_IN_CANCEL_ID, cancel, true),
            SyncAction::CancelSignIn,
        );
        let row = self
            .row(title)
            .description(help)
            .state(self.problem_with(Subject::Sync))
            .control(Self::buttons(again.into_iter().chain([cancel])))
            .into_any_element();
        self.lead_section(t!("sync-sign-in"), [row])
    }

    /// The address or name of the account, or nothing.
    pub(super) fn account_name(&self) -> SharedString {
        self.state
            .account
            .as_ref()
            .map_or_else(SharedString::default, |account| {
                account.name.reveal().to_owned().into()
            })
    }

    /// `row` with a button that deletes the data on the server, or that button's
    /// question in its place.
    pub(super) fn with_delete(&self, row: SettingsRow, label: SharedString) -> AnyElement {
        if self.panel.question == Some(Question::DeleteOnline) {
            return self.question(
                [
                    t!("sync-delete-question"),
                    t!("sync-delete-help"),
                    t!("sync-delete-confirm"),
                ],
                SyncAction::DeleteOnline,
            );
        }
        let delete = self.button(
            Button::new(DELETE_ID, label, self.state.can_delete_online())
                .named(t!("sync-delete-label")),
            |panel, window, cx| panel.ask(Question::DeleteOnline, window, cx),
        );
        row.control(delete).into_any_element()
    }

    /// Who is signed in, and how.
    pub(super) fn account_row(&self) -> AnyElement {
        let name = self.account_name();
        let how = match self.state.method() {
            Some(SyncMethod::Passkey) => t!("sync-account-passkey"),
            Some(SyncMethod::Google) => t!("sync-account-google"),
            Some(SyncMethod::Email) => t!("sync-account-email"),
            Some(SyncMethod::Words) => t!("sync-account-words"),
            None => SharedString::default(),
        };
        let title = if self.state.method() == Some(SyncMethod::Words) {
            t!("sync-words")
        } else if name.is_empty() {
            t!("sync-account")
        } else {
            name
        };
        let row = self.row(title).description(how);
        if self.state.set_up() {
            return if self.in_setup() {
                row.into_any_element()
            } else {
                self.with_delete(row, t!("sync-delete-action"))
            };
        }
        let other = self.request(
            Button::new(SIGN_IN_CANCEL_ID, t!("sync-account-other"), true),
            SyncAction::CancelSignIn,
        );
        let opens = self.state.setup_step() == SetupStep::Open;
        row.when(opens, |row| row.extra_description(t!("sync-open-account")))
            .control(other)
            .into_any_element()
    }
}

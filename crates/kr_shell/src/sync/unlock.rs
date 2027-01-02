//! Signed in: starting new synced data, or opening what the account has.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, div};
use kr_core::model::sync::{SyncAction, account::AccountFlag};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, tokens::settings::SETTINGS};

use super::{
    ASK_ID, PASSKEY_ID, STOP_ASKING_ID, TURN_ON_ID,
    parts::{Button, Page},
    setup::Subject,
};

impl Page<'_> {
    pub(super) fn start_section(&self) -> AnyElement {
        let button = self.button(
            Button::new(TURN_ON_ID, self.turn_on_label(), self.state.ready_online())
                .named(t!("sync-turn-on"))
                .accent(),
            |panel, _, cx| {
                panel.act_on(|state| state.turn_on_online(SyncAction::CreateOnline), cx);
            },
        );
        let turn_on = self
            .row(t!("sync-turn-on"))
            .description(
                self.online_need()
                    .unwrap_or_else(|| t!("sync-turn-on-help")),
            )
            .state(self.problem_with(Subject::Sync))
            .control(button)
            .into_any_element();
        self.lead_section(t!("sync-set-up"), [self.account_row(), turn_on])
    }

    /// The ways to open the data, easiest first.
    pub(super) fn open_section(&self) -> AnyElement {
        let state = self.state;
        let problem = self.problem_with(Subject::Sync);
        let problem = (!problem.is_empty()).then(|| self.row(problem).into_any_element());
        let passkey = state
            .account_has(AccountFlag::HasPasskey)
            .then(|| self.open_with_passkey());
        let device = state
            .account_has(AccountFlag::HasDevices)
            .then(|| self.open_with_device());
        let rows = [self.account_row()]
            .into_iter()
            .chain(problem)
            .chain(passkey)
            .chain(device)
            .chain([
                self.words_entry(false),
                self.with_delete(
                    self.row(t!("sync-start-over"))
                        .description(t!("sync-start-over-help")),
                    t!("sync-start-over-action"),
                ),
            ]);
        self.lead_section(t!("sync-open"), rows)
    }

    fn open_with_passkey(&self) -> AnyElement {
        let button = self.button(
            Button::new(
                PASSKEY_ID,
                t!("sync-passkey-action"),
                self.state.ready_online(),
            )
            .accent(),
            |panel, _, cx| {
                panel.act_on(
                    |state| state.turn_on_online(SyncAction::JoinWithPasskey),
                    cx,
                );
            },
        );
        self.row(t!("sync-passkey"))
            .description(t!("sync-open-passkey-help"))
            .state(self.problem_with(Subject::Passkey))
            .control(button)
            .into_any_element()
    }

    fn open_with_device(&self) -> AnyElement {
        let button = self.button(
            Button::new(
                ASK_ID,
                t!("sync-open-device-action"),
                self.state.ready_online(),
            )
            .named(t!("sync-open-device-label")),
            |panel, _, cx| {
                panel.act_on(|state| state.turn_on_online(SyncAction::AskDevice), cx);
            },
        );
        self.row(t!("sync-open-device"))
            .description(t!("sync-open-device-help"))
            .state(self.problem_with(Subject::Device))
            .control(button)
            .into_any_element()
    }

    /// The number that the user picks on the device that already syncs.
    pub(super) fn asked_section(&self) -> AnyElement {
        let number = self
            .state
            .account
            .as_ref()
            .map_or(0, |account| account.number);
        let number = div()
            .text_size(self.cx.theme().settings_font(SETTINGS.page_title_size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.style.foreground)
            .child(format!("{number:03}"));
        let stop = self.request(
            Button::new(STOP_ASKING_ID, t!("sync-cancel"), true),
            SyncAction::StopAsking,
        );
        let row = self
            .row(t!("sync-asked"))
            .description(t!("sync-asked-help"))
            .state(self.problem_with(Subject::Sync))
            .control(Self::buttons([number.into_any_element(), stop]))
            .into_any_element();
        self.lead_section(t!("sync-open"), [row])
    }
}

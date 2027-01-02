//! Sync that is set up: how it is going, and turning it off.

use gpui::{AnyElement, SharedString, prelude::*};
use kr_core::model::sync::{SyncAction, SyncProblem, SyncStatus, account::SyncMethod};
use kr_i18n::t;

use super::{
    Question, TURN_OFF_ID,
    parts::{Button, Page, problem_text},
};
use crate::library::visit_time;

impl Page<'_> {
    pub(super) fn status_sections(&self) -> Vec<AnyElement> {
        let key = self.key_to_save();
        if self.in_setup() {
            return key
                .into_iter()
                .chain([self.card([self.status_row()])])
                .collect();
        }
        // A missing recovery key comes first, so that nobody overlooks it.
        let first = key.or_else(|| self.state.needs_recovery_key().then(|| self.key_section()));
        let last =
            (self.state.recovery_key.is_none() && first.is_none()).then(|| self.key_section());
        let status = self.section(
            t!("sync-this-device"),
            [self.status_row(), self.place_row()],
        );
        // Whoever waits for approval comes before everything else.
        let request = self
            .state
            .request()
            .map(|request| self.request_section(request));
        request
            .into_iter()
            .chain(first)
            .chain([status, self.items_section(), self.devices_section()])
            .chain(last)
            .collect()
    }

    /// How the last sync went, or what stands in the way of the next one.
    fn progress(&self) -> SharedString {
        let state = self.state;
        if state.services_off() {
            return t!("services-off");
        }
        if let Some(problem) = state.problem {
            return problem_text(problem, state.uses_words());
        }
        state
            .synced_at_ms
            .and_then(|time| visit_time(time, self.cx))
            .map_or_else(
                || {
                    if state.busy() {
                        t!("sync-status-starting")
                    } else {
                        SharedString::default()
                    }
                },
                |time| t!("sync-last-time", time = time.to_string()),
            )
    }

    fn status_row(&self) -> AnyElement {
        if self.panel.question == Some(Question::TurnOff) {
            return self.question(
                [
                    t!("sync-turn-off-question"),
                    match self.state.method() {
                        None => t!("sync-turn-off-help"),
                        Some(SyncMethod::Words) => t!("sync-turn-off-words-help"),
                        Some(_) => t!("sync-turn-off-online-help"),
                    },
                    t!("sync-turn-off"),
                ],
                SyncAction::TurnOff,
            );
        }
        let state = self.state;
        let stopped = state.status == SyncStatus::Stopped;
        let title = if state.services_off() {
            t!("sync-status-paused")
        } else if stopped {
            t!("sync-status-stopped")
        } else {
            t!("sync-status-on")
        };
        // Trying again doesn't bring back a device that another one removed.
        let retry = !self.in_setup() && state.problem != Some(SyncProblem::Removed);
        let sync_now = retry.then(|| {
            let label = if state.busy() {
                t!("sync-status-syncing")
            } else if stopped {
                t!("sync-try-again")
            } else {
                t!("sync-now")
            };
            self.request(
                Button::new("sync-now", label, state.usable() && !state.busy()),
                SyncAction::SyncNow,
            )
        });
        let turn_off = self.button(
            Button::new(TURN_OFF_ID, t!("sync-turn-off"), true).named(t!("sync-turn-off-label")),
            |panel, window, cx| panel.ask(Question::TurnOff, window, cx),
        );
        self.row(title)
            .description(self.progress())
            .when(self.in_setup(), |row| {
                row.extra_description(t!("sync-status-setup"))
            })
            .control(Self::buttons(sync_now.into_iter().chain([turn_off])))
            .into_any_element()
    }

    /// Where the synced data is.
    fn place_row(&self) -> AnyElement {
        if self.state.method().is_some() {
            return self.account_row();
        }
        let open = self.request(
            Button::new("sync-folder-open", t!("sync-folder-open"), true).named(t!("sync-folder")),
            SyncAction::OpenFolder,
        );
        self.row(t!("sync-folder"))
            .description(self.state.folder.clone())
            .control(open)
            .into_any_element()
    }
}

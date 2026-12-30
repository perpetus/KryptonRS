//! The recovery key: showing a new one until it's saved, and replacing it.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, SharedString, div};
use kr_core::model::sync::SyncAction;
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, tokens::settings::SETTINGS};

use super::{
    COPY_KEY_ID, NEW_KEY_ID, Question,
    parts::{Button, Page},
};
use crate::settings::control_style::SettingsControlFrame as _;

impl Page<'_> {
    /// The new key, while the user still has to save it.
    ///
    /// The key itself has no accessible name, so a screen reader doesn't read it
    /// out loud. Copy and Save reach it without that.
    pub(super) fn key_to_save(&self) -> Option<AnyElement> {
        let key = self.state.recovery_key.as_ref()?;
        let shown = div()
            .w_full()
            .settings_field(&self.style)
            .py(SETTINGS.row_gap)
            .text_size(self.cx.theme().settings_font(SETTINGS.body_size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.style.foreground)
            .child(SharedString::from(key.reveal().to_owned()));
        let copy = if self.panel.copied {
            t!("sync-key-copied")
        } else {
            t!("sync-key-copy")
        };
        let copy = self.button(Button::new(COPY_KEY_ID, copy, true), |panel, _, cx| {
            panel.copied = true;
            panel.act(SyncAction::CopyRecoveryKey, cx);
            cx.notify();
        });
        let save = self.request(
            Button::new("sync-key-save", t!("sync-key-save-file"), true),
            SyncAction::SaveRecoveryKey,
        );
        let saved = self.request(
            Button::new("sync-key-saved", t!("sync-key-saved"), true).accent(),
            SyncAction::HideRecoveryKey,
        );
        let row = self
            .row(t!("sync-key-save"))
            .description(t!("sync-key-save-help"));
        let block = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(SETTINGS.row_gap)
            .child(shown)
            .child(Self::buttons([copy, save, saved]));
        Some(self.section(t!("sync-recovery-key"), [self.with_block(row, block)]))
    }

    /// Making a key where none was saved, or a new one for a lost one.
    pub(super) fn key_section(&self) -> AnyElement {
        let enabled = self.state.manageable();
        let row = if self.state.needs_recovery_key() {
            let create = self.request(
                Button::new(NEW_KEY_ID, t!("sync-key-create-action"), enabled)
                    .named(t!("sync-key-create"))
                    .accent(),
                SyncAction::NewRecoveryKey,
            );
            self.row(t!("sync-key-create"))
                .description(t!("sync-key-create-help"))
                .control(create)
                .into_any_element()
        } else if self.panel.question == Some(Question::ReplaceKey) {
            self.question(
                [
                    t!("sync-key-new-question"),
                    t!("sync-key-new-question-help"),
                    t!("sync-key-new-confirm"),
                ],
                SyncAction::NewRecoveryKey,
            )
        } else {
            let replace = self.button(
                Button::new(NEW_KEY_ID, t!("sync-key-new-action"), enabled)
                    .named(t!("sync-key-new")),
                |panel, window, cx| panel.ask(Question::ReplaceKey, window, cx),
            );
            self.row(t!("sync-key-new"))
                .description(t!("sync-key-new-help"))
                .control(replace)
                .into_any_element()
        };
        self.section(t!("sync-recovery-key"), [row])
    }
}

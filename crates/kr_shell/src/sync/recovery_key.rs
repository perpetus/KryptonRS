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

/// What the key is called: a recovery key for a folder, or else sync words.
#[derive(Clone, Copy)]
enum Text {
    Title,
    Save,
    SaveHelp,
    Saved,
    Create,
    CreateHelp,
    New,
    NewHelp,
    NewAction,
    Question,
    QuestionHelp,
}

impl Page<'_> {
    fn key_text(&self, text: Text) -> SharedString {
        let words = self.state.uses_words();
        match text {
            Text::Title if words => t!("sync-words"),
            Text::Title => t!("sync-recovery-key"),
            Text::Save if words => t!("sync-words-save"),
            Text::Save => t!("sync-key-save"),
            Text::SaveHelp if words => t!("sync-words-save-help"),
            Text::SaveHelp => t!("sync-key-save-help"),
            Text::Saved if words => t!("sync-words-saved"),
            Text::Saved => t!("sync-key-saved"),
            Text::Create if words => t!("sync-words-create"),
            Text::Create => t!("sync-key-create"),
            Text::CreateHelp if words => t!("sync-words-create-help"),
            Text::CreateHelp => t!("sync-key-create-help"),
            Text::New if words => t!("sync-words-new"),
            Text::New => t!("sync-key-new"),
            Text::NewHelp if words => t!("sync-words-new-help"),
            Text::NewHelp => t!("sync-key-new-help"),
            Text::NewAction if words => t!("sync-words-new-action"),
            Text::NewAction => t!("sync-key-new-action"),
            Text::Question if words => t!("sync-words-new-question"),
            Text::Question => t!("sync-key-new-question"),
            Text::QuestionHelp if words => t!("sync-words-new-question-help"),
            Text::QuestionHelp => t!("sync-key-new-question-help"),
        }
    }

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
            .map(|shown| match key.as_words() {
                Some(words) => shown.child(self.word_grid(&words)),
                None => shown.child(SharedString::from(key.reveal().to_owned())),
            });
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
            Button::new("sync-key-saved", self.key_text(Text::Saved), true).accent(),
            SyncAction::HideRecoveryKey,
        );
        let row = self
            .row(self.key_text(Text::Save))
            .description(self.key_text(Text::SaveHelp));
        let block = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(SETTINGS.row_gap)
            .child(shown)
            .child(Self::buttons([copy, save, saved]));
        Some(self.section(self.key_text(Text::Title), [self.with_block(row, block)]))
    }

    /// Making a key where none was saved, or a new one for a lost one.
    pub(super) fn key_section(&self) -> AnyElement {
        let enabled = self.state.manageable();
        let row = if self.state.needs_recovery_key() {
            let create = self.request(
                Button::new(NEW_KEY_ID, t!("sync-key-create-action"), enabled)
                    .named(self.key_text(Text::Create))
                    .accent(),
                SyncAction::NewRecoveryKey,
            );
            self.row(self.key_text(Text::Create))
                .description(self.key_text(Text::CreateHelp))
                .control(create)
                .into_any_element()
        } else if self.panel.question == Some(Question::ReplaceKey) {
            self.question(
                [
                    self.key_text(Text::Question),
                    self.key_text(Text::QuestionHelp),
                    t!("sync-key-new-confirm"),
                ],
                SyncAction::NewRecoveryKey,
            )
        } else {
            let replace = self.button(
                Button::new(NEW_KEY_ID, self.key_text(Text::NewAction), enabled)
                    .named(self.key_text(Text::New)),
                |panel, window, cx| panel.ask(Question::ReplaceKey, window, cx),
            );
            self.row(self.key_text(Text::New))
                .description(self.key_text(Text::NewHelp))
                .control(replace)
                .into_any_element()
        };
        let passkey = self.state.can_add_passkey().then(|| {
            let add = self.request(
                Button::new(
                    "sync-passkey-add",
                    t!("sync-add-passkey-action"),
                    !self.state.busy(),
                )
                .named(t!("sync-add-passkey")),
                SyncAction::AddPasskey,
            );
            self.row(t!("sync-add-passkey"))
                .description(t!("sync-add-passkey-help"))
                .control(add)
                .into_any_element()
        });
        self.section(self.key_text(Text::Title), [row].into_iter().chain(passkey))
    }
}

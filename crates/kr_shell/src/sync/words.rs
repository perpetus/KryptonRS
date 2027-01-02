//! Sync words: getting new ones, typing them, and showing them as a list.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, Pixels, SharedString, div, px};
use kr_core::model::sync::{SyncAction, words};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, tokens::settings::SETTINGS};

use super::{
    SyncPanel, TURN_ON_ID, WORDS_ENTER_ID, WORDS_START_ID,
    parts::{Button, Page},
    setup::Subject,
};
use crate::settings::control_style::SettingsControlFrame as _;

/// Room for a number and a long word.
const WORD_WIDTH: Pixels = px(120.0);

impl Page<'_> {
    /// Syncing without an account, for a new user or one who has words.
    pub(super) fn words_choice(&self) -> AnyElement {
        if self.panel.entering_words {
            return self.words_entry(true);
        }
        let start = self.button(
            Button::new(
                WORDS_START_ID,
                t!("sync-words-start"),
                self.state.ready_online(),
            ),
            |panel, _, cx| {
                panel.act_on(|state| state.turn_on_online(SyncAction::CreateOnline), cx);
            },
        );
        let enter = self.button(
            Button::new(
                WORDS_ENTER_ID,
                t!("sync-words-enter"),
                self.state.can_sign_in(),
            ),
            SyncPanel::enter_words,
        );
        self.row(t!("sync-words"))
            .description(self.online_need().unwrap_or_else(|| t!("sync-words-help")))
            .state(self.problem_with(Subject::Words))
            .control(Self::buttons([start, enter]))
            .into_any_element()
    }

    /// The field for the words of another device. `is_choice` offers a way back.
    pub(super) fn words_entry(&self, is_choice: bool) -> AnyElement {
        let typed = self.panel.words.read(self.cx).value();
        let typed_words: Vec<_> = words(typed).collect();
        let field = div()
            .w_full()
            .settings_field(&self.style)
            .flex()
            .items_center()
            .child(self.panel.words.clone());
        let count = (!typed_words.is_empty()).then(|| {
            div()
                .text_size(self.cx.theme().settings_font(SETTINGS.description_size))
                .text_color(self.style.secondary)
                .child(t!("sync-words-count", count = typed_words.len()))
                .into_any_element()
        });
        let open = self.button(
            Button::new(
                TURN_ON_ID,
                self.turn_on_label(),
                self.state.join_with_words(typed).is_some(),
            )
            .named(t!("sync-turn-on"))
            .accent(),
            |panel, _, cx| panel.join_with_words(cx),
        );
        let back = is_choice.then(|| {
            self.button(
                Button::new("sync-words-back", t!("sync-cancel"), true),
                |panel, window, cx| {
                    panel.leave_words(window, cx);
                },
            )
        });
        let title = if is_choice {
            t!("sync-words-enter-title")
        } else {
            t!("sync-words")
        };
        let row = self
            .row(title)
            .description(
                self.online_need()
                    .unwrap_or_else(|| t!("sync-words-enter-help")),
            )
            .extra_description(t!("sync-turn-on-online-join-help"))
            .state(self.problem_with(Subject::Words));
        let block = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(SETTINGS.row_gap)
            .child(field)
            .when(!typed_words.is_empty(), |block| {
                block.child(self.word_grid(&typed_words))
            })
            .child(Self::buttons([open].into_iter().chain(back).chain(count)));
        self.with_block(row, block)
    }

    /// The words with their numbers, to write down or to compare.
    ///
    /// They have no accessible names, so a screen reader doesn't read them out
    /// loud.
    pub(super) fn word_grid(&self, words: &[&str]) -> AnyElement {
        let size = self.cx.theme().settings_font(SETTINGS.body_size);
        let words = words.iter().enumerate().map(|(index, word)| {
            div()
                .w(WORD_WIDTH)
                .flex()
                .gap(SETTINGS.label_gap)
                .child(
                    div()
                        .text_color(self.style.secondary)
                        .child(format!("{}.", index + 1)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(self.style.foreground)
                        .child(SharedString::from((*word).to_owned())),
                )
        });
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(SETTINGS.row_gap)
            .text_size(size)
            .children(words)
            .into_any_element()
    }
}

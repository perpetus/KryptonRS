//! A stand-in for the answers, which the browser draws as a page of its own.

use gpui::{
    Context, IntoElement, ParentElement as _, Render, ScrollHandle, SharedString, Styled as _,
    Window, div, prelude::*, px,
};
use kr_core::metrics::chat_panel::{COLUMN_WIDTH, MARGIN};
use kr_ui::ActiveTheme as _;

struct Message {
    /// The user's own words.
    asked: bool,
    text: String,
}

/// The messages of the chat on screen.
#[derive(Default)]
pub(crate) struct FakeTranscript {
    messages: Vec<Message>,
    scroll: ScrollHandle,
}

impl FakeTranscript {
    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        self.messages.clear();
        cx.notify();
    }

    pub(super) fn ask(&mut self, text: &str, cx: &mut Context<Self>) {
        self.messages.push(Message {
            asked: true,
            text: text.to_owned(),
        });
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Adds to the answer after the last question.
    pub(super) fn answer(&mut self, text: &str, cx: &mut Context<Self>) {
        match self.messages.last_mut() {
            Some(last) if !last.asked => last.text.push_str(text),
            _ => self.messages.push(Message {
                asked: false,
                text: text.to_owned(),
            }),
        }
        self.scroll.scroll_to_bottom();
        cx.notify();
    }
}

impl Render for FakeTranscript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let messages = self.messages.iter().map(|message| {
            let lines = message.text.lines().map(|line| {
                div()
                    .min_h(px(8.0))
                    .child(SharedString::from(line.to_owned()))
            });
            if message.asked {
                div().w_full().flex().justify_end().child(
                    div()
                        .max_w_4_5()
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(theme.resolve_radius(theme.radii.overlay))
                        .bg(theme.palette.pill)
                        .children(lines),
                )
            } else {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(lines)
            }
        });
        div()
            .id("fake-transcript")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.palette.page_background)
            .text_color(theme.search.input)
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH + MARGIN * 2.0))
                    .p(px(MARGIN))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .children(messages),
            )
    }
}

//! The chat's question: a field that wraps, the pages that come along, the
//! model that answers, and Send or Stop.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Bounds, Context, Entity, Focusable as _, Pixels, Window, div, px};
use kr_core::{presentation::model_picker::PickerScope, state::chat_pages::ChatField};
use kr_ui::{
    ActiveTheme as _, prose_line_height, search_font_size,
    tokens::{
        chat_bar::CHAT_BAR, chat_panel::CHAT_PANEL, model_picker::MODEL_PICKER, search::OVERLAY,
    },
};

use super::{bottom::ChatBottom, parts::card};
use crate::{
    ShellSession,
    assistant::{
        chat_tools::{Press, SendButton, model_button, send_button},
        model_picker::ModelPicker,
        page_controls::PageControls,
        tab_picker::TabPicker,
    },
    chrome::tooltip::tooltip_dismiss,
    command_bar::{
        bar_menu::{BarMenu, BarMenuKind, MenuContent},
        chat_frame::{Draft, prose_size},
    },
};

impl ChatBottom {
    /// The question and the row of controls under it, `width` wide.
    pub(super) fn render_composer(
        &self,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let session = self.session.read(cx);
        let store = session.store();
        let agent = store.agent();
        let theme = cx.theme();
        let sides = (OVERLAY.border_width + CHAT_PANEL.question_padding) * 2.0;
        let font_size = search_font_size(theme, true);
        let text = prose_size(
            &Draft {
                text: &store.chat_panel().question().text,
                text_system: cx.text_system(),
            },
            f32::from(px(width) - sides),
            CHAT_BAR.maximum_lines,
            font_size,
            window.scale_factor(),
            theme,
        );
        let typing = self.question.focus_handle(cx).is_focused(window) && session.chat_typing();
        let send = if agent.status.live() {
            SendButton::Stop
        } else {
            SendButton::Send {
                ready: store.question_ready(),
            }
        };
        let tools = div()
            .w_full()
            .h(CHAT_BAR.tools_height)
            .flex()
            .items_center()
            .gap(CHAT_BAR.tools_gap)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(CHAT_BAR.button_gap)
                    .children(self.page_controls(session, cx)),
            )
            .children(agent.chat_model().map(|picked| {
                model_button(
                    picked,
                    self.menu_open(BarMenuKind::Models),
                    Rc::clone(&self.model_button),
                    Self::press(Self::toggle_model_menu, cx),
                    cx,
                )
            }))
            .child(send_button(
                send,
                Self::press(Self::press_send, cx),
                session.host(),
                cx,
            ));
        card(cx)
            .id("chat-question-card")
            .when(typing, |card| card.border_color(theme.accent))
            .px(CHAT_PANEL.question_padding)
            .pt(CHAT_PANEL.question_top)
            .pb(CHAT_PANEL.choice_gap)
            .cursor_text()
            // A press beside the text means the field too.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|chat, _, window, cx| chat.type_question(window, cx)),
            )
            .child(
                div()
                    .id("chat-question-field")
                    .w(text.width)
                    .h(text.height.max(prose_line_height(font_size)))
                    // The field keeps a press on its text for itself.
                    .capture_any_mouse_down(
                        cx.listener(|chat, _, window, cx| chat.type_question(window, cx)),
                    )
                    .child(self.question.clone()),
            )
            .child(tools)
            .into_any_element()
    }

    /// A control's action, which finds this view again when it runs.
    fn press(
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Press {
        let chat = cx.weak_entity();
        Box::new(move |window, cx| {
            drop(chat.update(cx, |chat, cx| act(chat, window, cx)));
        })
    }

    /// The tabs that come along, once something can answer.
    fn page_controls(&self, session: &ShellSession, cx: &Context<Self>) -> Vec<AnyElement> {
        if session.store().agent().chat_model().is_none() {
            return Vec::new();
        }
        let chat = self.session.downgrade();
        PageControls {
            session,
            field: ChatField::Chat,
            open: self.menu_open(BarMenuKind::Tabs),
            measured: Rc::clone(&self.tabs_button),
            choose: Self::press(Self::toggle_tab_menu, cx),
            on_page: Rc::new(move |page, bring, _, cx| {
                drop(chat.update(cx, |session, cx| session.bring_page(page, bring, cx)));
            }),
        }
        .render(cx)
    }

    fn press_send(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            if session.store().agent().status.live() {
                session.stop_answer(cx);
            } else {
                session.send_message(cx);
            }
        });
    }

    fn menu_open(&self, kind: BarMenuKind) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.kind == kind)
    }

    pub(super) fn toggle_model_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.model_button.get();
        self.toggle_menu(BarMenuKind::Models, place, window, cx, |session, cx| {
            ModelPicker::open(session, PickerScope::Chat, cx)
        });
    }

    fn toggle_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.tabs_button.get();
        self.toggle_menu(BarMenuKind::Tabs, place, window, cx, |session, cx| {
            TabPicker::open(session, ChatField::Chat, cx)
        });
    }

    /// Opens a menu at its button, or closes the one that is open there.
    fn toggle_menu(
        &mut self,
        kind: BarMenuKind,
        place: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
        content: impl FnOnce(&Entity<ShellSession>, &mut App) -> Option<MenuContent>,
    ) {
        if let Some(menu) = self.menu.take() {
            let same = menu.kind == kind;
            menu.close(cx);
            cx.notify();
            if same {
                return;
            }
        }
        let Some(content) = content(&self.session, cx) else {
            return;
        };
        tooltip_dismiss(cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        let place = (place, MODEL_PICKER.menu_gap);
        self.menu = Some(BarMenu::open(
            kind,
            content,
            &self.session,
            place,
            window,
            cx,
        ));
        cx.notify();
    }
}

//! The bar while it holds a question to the assistant: a field that wraps,
//! the pages that come along, the model that answers, and Send.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, Div, Entity,
    EntityInputHandler as _, Focusable as _, KeyDownEvent, Pixels, Subscription, Window, div, px,
};
use kr_core::{
    model::{address::AddressSelection, navigation::Disposition},
    presentation::model_picker::PickerScope,
    state::{chat_pages::ChatField, store::ChatStep},
};
use kr_ui::{
    ActiveTheme as _, TextInput, TextInputVariant,
    tokens::{chat_bar::CHAT_BAR, model_picker::MODEL_PICKER, motion::curves, search::OVERLAY},
};

use super::CommandBarView;
use crate::{
    ShellSession,
    assistant::{
        chat_tools::{Press, SendButton, chat_note, model_button, send_button},
        mark::AnimatedMark,
        model_picker::ModelPicker,
        page_controls::{OnPage, PageControls},
        tab_picker::TabPicker,
    },
    chrome::tooltip::tooltip_dismiss,
    command_bar::{
        ask_hint::ask_hint,
        bar_menu::BarMenuKind,
        chat_frame::{ChatFrame, input_margin},
    },
};

/// The parts of the bar that only a chat has. They're made with the first one.
#[derive(Default)]
pub(super) struct ChatBar {
    parts: Option<Parts>,
    shown: bool,
    /// The opening and the draft that the field last took over.
    synced: Option<(u32, u64)>,
    /// Counts the switches of this opening. The bar's own entrance covers the
    /// first state.
    switches: u32,
    /// Where the buttons with menus are in the window.
    model_button: Rc<Cell<Bounds<Pixels>>>,
    tabs_button: Rc<Cell<Bounds<Pixels>>>,
}

struct Parts {
    field: Entity<TextInput>,
    mark: Entity<AnimatedMark>,
    _focus: Subscription,
}

impl ChatBar {
    pub(super) const fn shown(&self) -> bool {
        self.shown
    }

    /// Starts over for a new opening of the bar.
    pub(super) fn reset(&mut self) {
        self.shown = false;
        self.synced = None;
        self.switches = 0;
    }

    /// Lets the bar's upper part come in after a switch.
    pub(super) fn arriving(&self, part: Div, cx: &App) -> AnyElement {
        let theme = cx.theme();
        if self.switches == 0 || !theme.animations_enabled(cx) {
            return part.into_any_element();
        }
        part.relative()
            .with_animation(
                ("command-bar-mode", self.switches),
                Animation::new(theme.duration(CHAT_BAR.switch_ms))
                    .with_easing(|t| curves::ONBOARDING_EASE_OUT.evaluate(t)),
                |part, t| part.opacity(t).top(CHAT_BAR.switch_shift * (1.0 - t)),
            )
            .into_any_element()
    }
}

impl CommandBarView {
    /// The field that has the keyboard: the question's or the search's.
    pub(super) fn field(&self) -> &Entity<TextInput> {
        match &self.chat.parts {
            Some(parts) if self.chat.shown => &parts.field,
            _ => &self.input,
        }
    }

    /// Whether an input method is still at work on the text.
    pub(super) fn composing(&self, window: &mut Window, cx: &mut App) -> bool {
        self.field().update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        })
    }

    fn new_chat_parts(window: &mut Window, cx: &mut Context<Self>) -> Parts {
        let weak = cx.weak_entity();
        let label = kr_i18n::t!("assistant-chat-field");
        let field = cx.new(|cx| {
            let mut field = TextInput::new("command-bar-chat", label, cx);
            field.set_prose(cx);
            field.set_placeholder(kr_i18n::t!("assistant-placeholder"), cx);
            field.on_change(move |text, _, cx| {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                if view.read(cx).syncing_editor {
                    return;
                }
                let text = text.to_owned();
                cx.defer(move |cx| view.update(cx, |bar, cx| bar.on_chat_changed(text, cx)));
            });
            field
        });
        let focus = cx.on_focus_in(&field.focus_handle(cx), window, |bar, _, cx| {
            bar.set_address_focused(true, cx);
        });
        Parts {
            field,
            mark: cx.new(|_| AnimatedMark::new(CHAT_BAR.mark_size)),
            _focus: focus,
        }
    }

    /// Follows the store into a chat and out of it, and takes over text that
    /// something other than typing wrote.
    pub(super) fn sync_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let (chatting, at, draft) = {
            let store = session.read(cx).store();
            let chatting = store.command_bar().chatting();
            let draft = &store.agent().draft;
            let at = (self.open_serial, draft.revision);
            let stale = chatting && self.chat.synced != Some(at);
            let text = stale.then(|| (draft.text.clone(), draft.selection));
            (chatting, at, text)
        };
        if chatting && self.chat.parts.is_none() {
            self.chat.parts = Some(Self::new_chat_parts(window, cx));
        }
        let attached = self.geometry.attached;
        if let Some(((text, selection), parts)) = draft.zip(self.chat.parts.as_ref()) {
            let field = parts.field.clone();
            self.syncing_editor = true;
            field.update(cx, |field, cx| {
                field.set_variant(TextInputVariant::CommandBar { attached }, cx);
                if field.value() != text {
                    field.set_value_notifying(text, window, cx);
                }
                let start = selection.start as usize;
                field.set_selected_text_range(
                    start..(selection.end as usize).max(start),
                    window,
                    cx,
                );
            });
            self.syncing_editor = false;
        }
        self.chat.synced = chatting.then_some(at);
        if self.chat.shown != chatting {
            self.chat.shown = chatting;
            self.finish_switch(window, cx);
        }
    }

    /// The other field takes the keyboard, and the bar's light greets it.
    fn finish_switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        tooltip_dismiss(cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        if self.hidden {
            return;
        }
        self.chat.switches += 1;
        self.field().focus_handle(cx).focus(window, cx);
        self.start_edge_shimmer(window, cx);
        if let Some(parts) = self.chat.parts.as_ref().filter(|_| self.chat.shown) {
            parts.mark.clone().update(cx, AnimatedMark::sweep);
        }
    }

    fn on_chat_changed(&self, text: String, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        if self.syncing_editor || !self.chat.shown {
            return;
        }
        let selection = self.field().read(cx).selection_utf16();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a question is far shorter than u32 UTF-16 code units"
        )]
        let selection = AddressSelection {
            start: selection.start as u32,
            end: selection.end as u32,
            composing: false,
        };
        session.update(cx, |session, cx| session.edit_chat(text, selection, cx));
    }

    pub(super) fn open_chat(&self, cx: &mut App) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, ShellSession::open_chat);
        }
    }

    fn leave_chat(&self, cx: &mut App) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, ShellSession::leave_chat);
        }
    }

    /// Whether Tab turns the search into a chat now.
    pub(super) fn offers_chat(&self, cx: &App) -> bool {
        self.session
            .upgrade()
            .is_some_and(|session| session.read(cx).store().tab_opens_chat())
    }

    /// Keys of the bar during a chat. An input method has had them first.
    pub(super) fn on_chat_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        let on_button = self.button_focused(window, cx);
        match event.keystroke.key.as_str() {
            "escape" => self.leave_chat(cx),
            "tab" if modifiers.control || modifiers.alt => return,
            "tab" if modifiers.shift && !on_button => self.leave_chat(cx),
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "down" if modifiers.alt && !modifiers.control && !modifiers.shift => {
                self.open_model_menu(window, cx);
            }
            _ if on_button => return,
            // The field starts a new line.
            "enter" if modifiers.shift => return,
            "enter" if event.is_held => {}
            "enter" => self.accept_command(Disposition::CurrentTab, cx),
            "down"
                if plain && (self.row_chosen(cx) || self.field().read(cx).on_edge_line(true)) =>
            {
                self.step_row(ChatStep::Next, cx);
            }
            "up" if plain && self.row_chosen(cx) => self.step_row(ChatStep::Previous, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row_chosen(&self, cx: &App) -> bool {
        self.session.upgrade().is_some_and(|session| {
            let session = session.read(cx);
            session.store().command_bar().selected().is_some()
        })
    }

    fn step_row(&self, step: ChatStep, cx: &mut App) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, |session, cx| session.step_chat_row(step, cx));
        }
    }

    pub(super) fn open_model_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = (self.chat.model_button.get(), MODEL_PICKER.menu_gap);
        self.toggle_menu(BarMenuKind::Models, place, window, cx, |session, cx| {
            ModelPicker::open(session, PickerScope::Question, cx)
        });
    }

    /// The question, and the row of controls under it.
    pub(super) fn render_chat(
        &self,
        frame: ChatFrame,
        session: &ShellSession,
        cx: &Context<Self>,
    ) -> Div {
        let Some(parts) = &self.chat.parts else {
            return div();
        };
        let theme = cx.theme();
        let icon = theme.spacing.icon_size;
        let first_line = px(self.geometry.input_height_dip);
        let mark = div()
            .relative()
            .flex_none()
            .w(icon)
            .h(first_line)
            .mr(OVERLAY.icon_gap)
            .child(
                div()
                    .absolute()
                    .left((icon - CHAT_BAR.mark_size) / 2.0)
                    .top((first_line - CHAT_BAR.mark_size) / 2.0)
                    .child(parts.mark.clone()),
            );
        let question = div()
            .w_full()
            .h(frame.field_height)
            .flex()
            .child(mark)
            .child(
                div()
                    .flex_none()
                    .w(frame.text.width)
                    .h(frame.text.height)
                    .mt((frame.field_height - frame.text.height) / 2.0)
                    .child(parts.field.clone()),
            );
        let agent = session.store().agent();
        let weak = cx.weak_entity();
        let press = |act: fn(&mut Self, &mut Window, &mut Context<Self>)| -> Press {
            let bar = weak.clone();
            Box::new(move |window, cx| {
                drop(bar.update(cx, |bar, cx| act(bar, window, cx)));
            })
        };
        let start = match chat_note(agent, true, cx) {
            Some(note) => vec![note],
            None => PageControls {
                session,
                field: ChatField::SearchBar,
                open: self.menu_open(BarMenuKind::Tabs),
                measured: Rc::clone(&self.chat.tabs_button),
                choose: press(Self::open_tab_menu),
                on_page: self.on_page(cx),
            }
            .render(cx),
        };
        let ready = !agent.draft.text.trim().is_empty() && agent.picked().is_some();
        let tools = div()
            .w_full()
            .h(CHAT_BAR.tools_height)
            .mb(CHAT_BAR.tools_bottom)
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
                    .children(start),
            )
            .children(agent.picked().map(|picked| {
                model_button(
                    picked,
                    self.menu_open(BarMenuKind::Models),
                    Rc::clone(&self.chat.model_button),
                    press(Self::open_model_menu),
                    cx,
                )
            }))
            .child(send_button(
                SendButton::Send { ready },
                press(|bar, _, cx| bar.accept_question(cx)),
                session.host(),
                cx,
            ));
        div()
            .w_full()
            .px(input_margin(self.geometry.attached, theme))
            .flex()
            .flex_col()
            .child(question)
            .child(tools)
    }

    fn open_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = (self.chat.tabs_button.get(), MODEL_PICKER.menu_gap);
        self.toggle_menu(BarMenuKind::Tabs, place, window, cx, |session, cx| {
            TabPicker::open(session, ChatField::SearchBar, cx)
        });
    }

    fn on_page(&self, cx: &Context<Self>) -> OnPage {
        let (bar, session) = (cx.weak_entity(), self.session.clone());
        Rc::new(move |page, bring, window, cx| {
            drop(bar.update(cx, |bar, cx| {
                bar.field().focus_handle(cx).focus(window, cx);
            }));
            drop(session.update(cx, |session, cx| session.bring_page(page, bring, cx)));
        })
    }

    /// Sends the question itself, whatever row is highlighted.
    fn accept_question(&self, cx: &mut App) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, ShellSession::send_question);
        }
    }

    /// The button at the end of the search field that says what Tab does.
    pub(super) fn render_chat_hint(&self, cx: &Context<Self>) -> Option<AnyElement> {
        ask_hint(
            px(self.geometry.card_bounds.width),
            px(self.geometry.input_height_dip),
            cx.listener(|bar, _, _, cx| {
                bar.open_chat(cx);
                cx.stop_propagation();
            }),
            cx,
        )
    }
}

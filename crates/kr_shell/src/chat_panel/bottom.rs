//! The part of the chat below the browser's answers: the cards that wait for
//! the user, what to ask next, and the question. It is as high as they need.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, FocusHandle, Focusable as _,
    KeyDownEvent, Pixels, Render, ScrollHandle, SharedString, Subscription, WeakEntity, Window,
    WindowHandle, canvas, div, px,
};
use kr_core::{
    core::ids::AgentRecordId,
    metrics::chat_panel::{COLUMN_WIDTH, MARGIN},
    model::address::AddressSelection,
    state::agent::ChatDraft,
};
use kr_ui::{
    ActiveTheme as _, TextInput, TextInputVariant, search_font_size,
    tokens::{chat_panel::CHAT_PANEL, search::OVERLAY},
};

use super::{
    hand_over_card::HandOverCard,
    parts::{card, ground, note},
    request_card::{RequestShield, render_request},
    suggestions::render_suggestions,
};
use crate::{
    ChatPart, ShellSession,
    assistant::chat_tools::chat_note,
    chrome::tooltip::tooltip_dismiss,
    command_bar::{
        bar_menu::{BarMenu, BarMenuView, Closed, MenuOwner, apply_choice},
        chat_frame::{Draft, prose_size},
    },
};

/// What the fields took over last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Followed {
    question: u64,
    /// The card with its task's revision.
    task: Option<(AgentRecordId, u64)>,
    /// The last request for the keyboard, and the last loss of it.
    focus: u32,
    left: u32,
}

/// The heights of the cards and of the question, as they were laid out.
#[derive(Default)]
struct Heights {
    cards: Cell<Pixels>,
    question: Cell<Pixels>,
}

pub(crate) struct ChatBottom {
    pub(super) session: Entity<ShellSession>,
    pub(super) question: Entity<TextInput>,
    task: Entity<TextInput>,
    followed: Followed,
    /// A field takes over text that wasn't typed in it.
    writing: bool,
    /// The window whose field has, or had, the keyboard.
    typing_window: Option<AnyWindowHandle>,
    shield: RequestShield,
    pub(super) menu: Option<BarMenu>,
    pub(super) model_button: Rc<Cell<Bounds<Pixels>>>,
    pub(super) tabs_button: Rc<Cell<Bounds<Pixels>>>,
    heights: Rc<Heights>,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

type Record = fn(&mut ShellSession, String, AddressSelection, &mut Context<ShellSession>);

impl ChatBottom {
    pub(super) fn new(session: Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let signal = session.read(cx).chat_signal();
        let subscription = cx.observe(&signal, |chat, _, cx| {
            chat.follow(cx);
            cx.notify();
        });
        let question = Self::field(
            "chat-question",
            kr_i18n::t!("assistant-question-field"),
            ShellSession::edit_question,
            cx,
        );
        let chat = cx.weak_entity();
        question.update(cx, |field, cx| {
            field.set_placeholder(kr_i18n::t!("assistant-placeholder"), cx);
            // The field is still being updated when it reports Enter, and
            // sending empties it.
            field.on_submit(move |_, _, cx| {
                let chat = chat.clone();
                cx.defer(move |cx| {
                    drop(chat.update(cx, |chat, cx| {
                        chat.session.update(cx, ShellSession::send_message);
                    }));
                });
            });
        });
        let task = Self::field(
            "chat-hand-over-task",
            kr_i18n::t!("assistant-hand-over-task-field"),
            ShellSession::edit_program_task,
            cx,
        );
        Self {
            // Requests for the keyboard from before this view still count.
            followed: Followed {
                left: session.read(cx).chat_left(),
                ..Followed::default()
            },
            session,
            question,
            task,
            writing: false,
            typing_window: None,
            shield: RequestShield::default(),
            menu: None,
            model_button: Rc::default(),
            tabs_button: Rc::default(),
            heights: Rc::default(),
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        }
    }

    /// A field whose typing goes to `record`.
    fn field(
        id: &'static str,
        label: SharedString,
        record: Record,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        let chat = cx.weak_entity();
        cx.new(|cx| {
            let mut field = TextInput::new(id, label, cx);
            field.set_prose(cx);
            field.set_variant(TextInputVariant::CommandBar { attached: true }, cx);
            let source = cx.weak_entity();
            field.on_change(move |text, _, cx| {
                let writing = chat.upgrade().is_none_or(|chat| chat.read(cx).writing);
                if writing {
                    return;
                }
                let (chat, source, text) = (chat.clone(), source.clone(), text.to_owned());
                cx.defer(move |cx| {
                    let Some(selection) = source.upgrade().map(|field| selection(&field, cx))
                    else {
                        return;
                    };
                    drop(chat.update(cx, |chat, cx| {
                        chat.session
                            .update(cx, |session, cx| record(session, text, selection, cx));
                    }));
                });
            });
            field
        })
    }

    /// Follows what needs no window: the card on screen, a closed chat, and a
    /// press elsewhere that took the keyboard.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let (shown, left, request) = {
            let session = self.session.read(cx);
            (
                !session.chat_region(ChatPart::Bottom).is_empty(),
                session.chat_left(),
                session
                    .store()
                    .agent()
                    .chat_requests()
                    .next()
                    .map(|row| row.id),
            )
        };
        self.shield.follow(request);
        if std::mem::replace(&mut self.followed.left, left) != left {
            self.leave_typing(cx);
        }
        if !shown && let Some(menu) = self.menu.take() {
            menu.close(cx);
        }
    }

    /// Takes over text that wasn't typed here, and a request for the keyboard.
    fn follow_in_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.newest(cx);
        let before = std::mem::replace(&mut self.followed, next);
        if before.question != next.question {
            let draft = {
                let store = self.session.read(cx).store();
                store.chat_panel().question().clone()
            };
            let field = self.question.clone();
            self.write(&field, draft, window, cx);
        }
        if before.task != next.task {
            let draft = {
                let store = self.session.read(cx).store();
                store.chat_panel().hand_over().map(|form| form.task.clone())
            };
            let field = self.task.clone();
            self.write(&field, draft.unwrap_or_default(), window, cx);
        }
        if before.focus != next.focus {
            self.type_question(window, cx);
        }
    }

    fn newest(&self, cx: &App) -> Followed {
        let panel = self.session.read(cx).store().chat_panel();
        Followed {
            question: panel.question().revision,
            task: panel
                .hand_over()
                .map(|form| (form.card, form.task.revision)),
            focus: panel.focus(),
            left: self.followed.left,
        }
    }

    fn write(
        &mut self,
        field: &Entity<TextInput>,
        draft: ChatDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.writing = true;
        field.update(cx, |field, cx| {
            use gpui::EntityInputHandler as _;
            if field.value() != draft.text {
                field.set_value_notifying(draft.text, window, cx);
            }
            let start = draft.selection.start as usize;
            let end = (draft.selection.end as usize).max(start);
            field.set_selected_text_range(start..end, window, cx);
        });
        self.writing = false;
    }

    /// Puts the keyboard in the question's field.
    ///
    /// The chat can be a child window, which never counts as the active
    /// window, so its fields get no focus events. Each way into a field claims
    /// the keyboard itself.
    pub(super) fn type_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.question.focus_handle(cx);
        self.type_in(&field, window, cx);
    }

    fn type_in(&mut self, field: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        field.focus(window, cx);
        self.typing_window = Some(window.window_handle());
        self.claim_keyboard(cx);
        cx.notify();
    }

    fn claim_keyboard(&self, cx: &mut Context<Self>) {
        let session = self.session.downgrade();
        cx.defer(move |cx| drop(session.update(cx, ShellSession::claim_chat_text)));
    }

    fn typing(&self, window: &Window, cx: &App) -> bool {
        self.question.focus_handle(cx).is_focused(window)
            || self.task.focus_handle(cx).is_focused(window)
    }

    /// Takes the caret out of the chat after something else took the keyboard.
    fn leave_typing(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.typing_window.take() else {
            return;
        };
        let chat = cx.weak_entity();
        cx.defer(move |cx| {
            drop(handle.update(cx, |_, window, cx| {
                let typing = chat
                    .upgrade()
                    .is_some_and(|chat| chat.read(cx).typing(window, cx));
                if typing {
                    window.blur(cx);
                }
            }));
        });
    }

    /// Hands the keyboard back to the page.
    fn return_keyboard(&self, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.leave_chat_text(cx);
            let browser = Rc::clone(session.browser());
            cx.defer(move |cx| browser.focus_page(cx));
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let typing = self.typing(window, cx);
        match event.keystroke.key.as_str() {
            "escape" if typing => self.return_keyboard(cx),
            "down" if modifiers.alt && !modifiers.control && typing => {
                self.toggle_model_menu(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The question's column.
    fn column_width(&self, cx: &App) -> f32 {
        let region = self.session.read(cx).chat_region(ChatPart::Bottom);
        (region.width - MARGIN * 2.0).clamp(0.0, COLUMN_WIDTH)
    }

    /// Everything above the question that waits for the user.
    fn cards(&self, width: f32, window: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        let session = self.session.read(cx);
        let store = session.store();
        let agent = store.agent();
        let mut cards = Vec::new();
        if !agent.notice.is_empty() {
            cards.push(note(agent.notice.clone().into(), cx).into_any_element());
        }
        if !session.chat_transcript().is_empty() {
            // Without answers the note is where they would be.
            cards.extend(chat_note(agent, false, cx));
        }
        if let Some(request) = agent.chat_requests().next() {
            cards.push(render_request(
                card(cx),
                request,
                agent.chat_requests().count(),
                &self.shield,
                &self.session,
                cx,
            ));
        }
        if let Some((card, form)) = agent.hand_over().zip(store.chat_panel().hand_over()) {
            let theme = cx.theme();
            let sides =
                (OVERLAY.border_width + CHAT_PANEL.card_padding + CHAT_PANEL.inset_padding) * 2.0;
            let task_size = prose_size(
                &Draft {
                    text: &form.task.text,
                    text_system: cx.text_system(),
                },
                width - f32::from(sides),
                CHAT_PANEL.task_lines,
                search_font_size(theme, true),
                window.scale_factor(),
                theme,
            );
            let field = self.task.focus_handle(cx);
            let task = div()
                .id("chat-task-field")
                .size_full()
                .capture_any_mouse_down(cx.listener(move |chat, _, window, cx| {
                    chat.type_in(&field, window, cx);
                }))
                .child(self.task.clone());
            cards.push(
                HandOverCard {
                    card,
                    form,
                    task: Some(task.into_any_element()),
                    task_size,
                    session: &self.session,
                }
                .render(cx),
            );
        }
        cards.extend(render_suggestions(&self.session, cx));
        cards
    }

    /// Notes how high one of the two parts came out, and tells the session.
    fn measure(&self, cards: bool) -> AnyElement {
        let heights = Rc::clone(&self.heights);
        let session = self.session.downgrade();
        canvas(
            move |bounds, _, cx| {
                let part = if cards {
                    &heights.cards
                } else {
                    &heights.question
                };
                if part.replace(bounds.size.height) != bounds.size.height {
                    heights.tell(&session, cx);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

impl Heights {
    /// Gives the session the room that both parts need together.
    fn tell(self: &Rc<Self>, session: &WeakEntity<ShellSession>, cx: &mut App) {
        let heights = Rc::clone(self);
        let session = session.clone();
        cx.defer(move |cx| {
            let height = heights.cards.get() + heights.question.get();
            drop(session.update(cx, |session, cx| {
                session.set_chat_footer(f32::from(height), cx);
            }));
        });
    }
}

/// The field's selection in UTF-16 code units.
fn selection(field: &Entity<TextInput>, cx: &App) -> AddressSelection {
    let range = field.read(cx).selection_utf16();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a question is far shorter than u32 UTF-16 code units"
    )]
    let at = |index: usize| index as u32;
    AddressSelection {
        start: at(range.start),
        end: at(range.end),
        composing: false,
    }
}

impl MenuOwner for ChatBottom {
    fn keep_menu(&mut self, open: &Rc<Cell<bool>>, popup: WindowHandle<BarMenuView>) -> bool {
        let menu = self.menu.as_mut().filter(|menu| menu.is(open));
        menu.map(|menu| menu.set_popup(popup)).is_some()
    }

    fn menu_closed(
        &mut self,
        open: &Rc<Cell<bool>>,
        closed: Closed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.take_if(|menu| menu.is(open)).is_none() {
            return;
        }
        cx.notify();
        if closed != Closed::Deactivated && self.typing_window.is_some() && self.typing(window, cx)
        {
            // The menu had the keyboard meanwhile.
            self.claim_keyboard(cx);
        }
        if let Closed::Chosen(choice) = closed {
            self.session
                .update(cx, |session, cx| apply_choice(session, &choice, cx));
        }
    }
}

impl Render for ChatBottom {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .session
            .read(cx)
            .chat_region(ChatPart::Bottom)
            .is_empty()
        {
            tooltip_dismiss(cx);
            return div().into_any_element();
        }
        if self.newest(cx) != self.followed {
            let chat = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                drop(chat.update(cx, |chat, cx| chat.follow_in_window(window, cx)));
            });
        }
        let layout = self.session.read(cx).layout();
        let width = self.column_width(cx);
        let cards = self.cards(width, window, cx);
        if cards.is_empty() && self.heights.cards.replace(px(0.0)) != px(0.0) {
            // Nothing is left to measure, so the answers get the room back here.
            self.heights.tell(&self.session.downgrade(), cx);
        }
        let question = self.render_composer(width, window, cx);
        ground(ChatPart::Bottom, &layout, cx)
            .id("chat-bottom")
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .when(!cards.is_empty(), |chat| {
                chat.child(
                    div()
                        .id("chat-cards")
                        .w(px(width))
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .pt(CHAT_PANEL.gap)
                                .flex()
                                .flex_col()
                                .gap(CHAT_PANEL.gap)
                                .child(self.measure(true))
                                .children(cards),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .pt(CHAT_PANEL.gap)
                    .pb(px(MARGIN))
                    .child(self.measure(false))
                    .child(question),
            )
            .into_any_element()
    }
}

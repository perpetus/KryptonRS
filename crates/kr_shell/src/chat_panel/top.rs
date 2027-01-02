//! The chat's title and buttons. While there are no answers this part covers
//! their place too, and offers something to start with.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, Pixels, Render, ScrollHandle,
    SharedString, Subscription, Window, WindowHandle, canvas, div, px,
};
use kr_core::{
    layout::chat_panel::ChatPlace, metrics::chat_panel::HEADER_HEIGHT, model::agent::AgentOption,
};
use kr_ui::{
    ActiveTheme as _, IconButton, IconRole,
    tokens::{chat_bar::CHAT_BAR, chat_panel::CHAT_PANEL, chats_menu::CHATS_MENU},
};

use super::{chats_menu::ChatsMenu, offers::offer, parts::ground};
use crate::{
    ChatPart, ShellSession,
    assistant::{chat_tools::chat_note, mark::AnimatedMark},
    chrome::tooltip::{hover_tooltip, tooltip_dismiss},
    command_bar::{
        bar_menu::{
            BarMenu, BarMenuKind, BarMenuView, Closed, MenuContent, MenuOwner, apply_choice,
        },
        chat_rows::empty_chat_rows,
    },
};

pub(crate) struct ChatTop {
    session: Entity<ShellSession>,
    /// Beside the title.
    mark: Entity<AnimatedMark>,
    /// Over an empty chat.
    greeting: Entity<AnimatedMark>,
    /// The empty chat was on screen after the last change.
    greeted: bool,
    menu: Option<BarMenu>,
    menu_button: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl ChatTop {
    pub(super) fn new(session: Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let signal = session.read(cx).chat_signal();
        let subscription = cx.observe(&signal, |chat, _, cx| {
            chat.follow(cx);
            cx.notify();
        });
        let mut chat = Self {
            session,
            mark: cx.new(|_| AnimatedMark::new(CHAT_BAR.mark_size)),
            greeting: cx.new(|_| AnimatedMark::new(CHAT_PANEL.greeting_mark)),
            greeted: false,
            menu: None,
            menu_button: Rc::default(),
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        };
        chat.follow(cx);
        chat
    }

    /// Moves the marks with the chat, and closes a menu whose button is gone.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let (shown, empty, busy) = {
            let session = self.session.read(cx);
            let shown = !session.chat_region(ChatPart::Top).is_empty();
            let empty = session.chat_transcript().is_empty();
            (shown, empty, session.store().agent().status.busy())
        };
        let greets = shown && empty;
        let arrives = greets && !self.greeted;
        self.greeted = greets;
        self.mark.update(cx, |mark, cx| {
            mark.set_working(shown && !empty && busy, cx);
        });
        self.greeting.update(cx, |mark, cx| {
            if arrives {
                mark.enter(cx);
            }
            mark.set_working(greets && busy, cx);
        });
        if !shown && let Some(menu) = self.menu.take() {
            menu.close(cx);
        }
    }

    fn toggle_menu(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            menu.close(cx);
            cx.notify();
            return;
        }
        let Some(body) = ChatsMenu::new(self.session.read(cx)) else {
            return;
        };
        tooltip_dismiss(cx);
        self.menu = Some(BarMenu::open(
            BarMenuKind::Chats,
            MenuContent::List(Box::new(body)),
            &self.session,
            (self.menu_button.get(), CHATS_MENU.menu_gap),
            window,
            cx,
        ));
        cx.notify();
    }

    fn button(
        &self,
        id: &'static str,
        icon: IconRole,
        label: SharedString,
        press: impl Fn(&mut ShellSession, &mut Context<ShellSession>) + 'static,
        cx: &App,
    ) -> AnyElement {
        let session = self.session.clone();
        let button = icon_button(id, icon, label.clone(), cx).on_click(move |_, _, cx| {
            session.update(cx, |session, cx| press(session, cx));
            cx.stop_propagation();
        });
        self.with_tooltip(id, label, button).into_any_element()
    }

    fn with_tooltip(
        &self,
        id: &'static str,
        label: SharedString,
        button: impl IntoElement,
    ) -> gpui::Stateful<Div> {
        let hover = format!("{id}-tip");
        div()
            .id(SharedString::from(hover))
            .relative()
            .flex_none()
            .on_hover(hover_tooltip(&self.session.downgrade(), id, label))
            .child(button)
    }

    fn chats_button(&self, cx: &Context<Self>) -> AnyElement {
        let label = kr_i18n::t!("assistant-saved-chats");
        let id = "chat-saved";
        let measured = Rc::clone(&self.menu_button);
        let button = icon_button(id, IconRole::History, label.clone(), cx)
            .active(self.menu.is_some())
            .on_click(cx.listener(|chat, _, window, cx| {
                chat.toggle_menu(window, cx);
                cx.stop_propagation();
            }));
        self.with_tooltip(id, label, button)
            .child(
                canvas(
                    move |bounds, window, _| measured.set(window.visual_bounds(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    fn header(&self, empty: bool, cx: &Context<Self>) -> Div {
        let session = self.session.read(cx);
        let store = session.store();
        let agent = store.agent();
        let theme = cx.theme();
        let page = store.chat_place() == ChatPlace::Page;
        let title = if agent.title.is_empty() {
            kr_i18n::t!("assistant-new-chat")
        } else {
            agent.title.clone().into()
        };
        div()
            .flex_none()
            .w_full()
            .h(px(HEADER_HEIGHT))
            .px(CHAT_PANEL.header_padding)
            .flex()
            .items_center()
            .gap(CHAT_PANEL.header_gap)
            .when(!empty, |row| {
                row.child(
                    div()
                        .flex_none()
                        .size(CHAT_BAR.mark_size)
                        .child(self.mark.clone()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(CHAT_PANEL.header_gap)
                    .truncate()
                    .text_size(theme.scale_font(theme.typography.size))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!empty, |title_box| title_box.child(title)),
            )
            .when(!agent.chats().is_empty(), |row| {
                row.child(self.chats_button(cx))
            })
            .when(agent.chat.is_some(), |row| {
                row.child(self.button(
                    "chat-new",
                    IconRole::Compose,
                    kr_i18n::t!("assistant-new-chat"),
                    ShellSession::start_new_chat,
                    cx,
                ))
                .child(if page {
                    self.button(
                        "chat-dock",
                        IconRole::PanelRight,
                        kr_i18n::t!("assistant-show-beside"),
                        |session, cx| session.move_chat(false, cx),
                        cx,
                    )
                } else {
                    self.button(
                        "chat-to-tab",
                        IconRole::WindowArrowUp,
                        kr_i18n::t!("assistant-open-in-tab"),
                        |session, cx| session.move_chat(true, cx),
                        cx,
                    )
                })
            })
            .when(!page, |row| {
                row.child(self.button(
                    "chat-close",
                    IconRole::Close,
                    kr_i18n::t!("assistant-close-chat"),
                    ShellSession::close_chat,
                    cx,
                ))
            })
    }

    /// The mark, a greeting and what there is to start with.
    fn greeting(&self, cx: &App) -> AnyElement {
        let session = self.session.read(cx);
        let store = session.store();
        let agent = store.agent();
        let theme = cx.theme();
        let starting = agent.status.live() || agent.options.has(AgentOption::Transcript);
        let rows = if starting {
            Vec::new()
        } else {
            empty_chat_rows(store)
        };
        let offers = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| offer(index, row, &self.session, cx));
        let greeting = if starting {
            agent.title.clone().into()
        } else {
            kr_i18n::t!("assistant-greeting")
        };
        div()
            .id("chat-greeting")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .w_full()
                    .p(CHAT_PANEL.greeting_gap)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(CHAT_PANEL.greeting_gap)
                    .child(
                        div()
                            .flex_none()
                            .size(CHAT_PANEL.greeting_mark)
                            .child(self.greeting.clone()),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .text_center()
                            .text_size(
                                theme.scale_font(theme.typography.size * CHAT_PANEL.greeting_scale),
                            )
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(greeting),
                    )
                    .children(chat_note(agent, false, cx))
                    .child(
                        div()
                            .w_full()
                            .max_w(CHAT_PANEL.offers_width)
                            .flex()
                            .flex_col()
                            .children(offers),
                    ),
            )
            .into_any_element()
    }
}

fn icon_button(id: &'static str, icon: IconRole, label: SharedString, cx: &App) -> IconButton {
    IconButton::new(id, icon, label)
        .size(CHAT_PANEL.header_button)
        .icon_size(CHAT_PANEL.header_icon)
        .color(cx.theme().search.text)
        .surface(kr_ui::IconSurface::Menu)
        .tab_stop()
}

impl MenuOwner for ChatTop {
    fn keep_menu(&mut self, open: &Rc<Cell<bool>>, popup: WindowHandle<BarMenuView>) -> bool {
        let menu = self.menu.as_mut().filter(|menu| menu.is(open));
        menu.map(|menu| menu.set_popup(popup)).is_some()
    }

    fn menu_closed(
        &mut self,
        open: &Rc<Cell<bool>>,
        closed: Closed,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.take_if(|menu| menu.is(open)).is_none() {
            return;
        }
        cx.notify();
        if let Closed::Chosen(choice) = closed {
            self.session
                .update(cx, |session, cx| apply_choice(session, &choice, cx));
        }
    }
}

impl Render for ChatTop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let layout = session.layout();
        let empty = session.chat_transcript().is_empty();
        if session.chat_region(ChatPart::Top).is_empty() {
            return div().into_any_element();
        }
        ground(ChatPart::Top, &layout, cx)
            .flex()
            .flex_col()
            .child(self.header(empty, cx))
            .when(empty, |chat| chat.child(self.greeting(cx)))
            .into_any_element()
    }
}

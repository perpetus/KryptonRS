//! The menu of saved chats behind the button in the chat's title.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Pixels, Role, ScrollHandle, SharedString, Size, div, size};
use kr_core::core::ids::AgentRecordId;
use kr_ui::{ActiveTheme as _, tokens::chats_menu::CHATS_MENU};

use crate::{
    ShellSession,
    command_bar::bar_menu::{BarChoice, BarMenuView, MenuBody},
};

struct Row {
    id: AgentRecordId,
    title: SharedString,
    detail: SharedString,
}

pub(super) struct ChatsMenu {
    rows: Vec<Row>,
    current: Option<usize>,
    scroll: ScrollHandle,
}

impl ChatsMenu {
    /// Nothing without saved chats.
    pub(super) fn new(session: &ShellSession) -> Option<Self> {
        let agent = session.store().agent();
        let rows = agent
            .chats()
            .iter()
            .map(|chat| Row {
                id: chat.id,
                title: chat.title.clone().into(),
                detail: chat.detail.clone().into(),
            })
            .collect::<Vec<_>>();
        let current = rows.iter().position(|row| Some(row.id) == agent.chat);
        (!rows.is_empty()).then(|| Self {
            rows,
            current,
            scroll: ScrollHandle::new(),
        })
    }

    fn render_row(
        &self,
        index: usize,
        row: &Row,
        lit: bool,
        cx: &Context<BarMenuView>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let highlight = theme.menu_highlight();
        let outline = if self.current == Some(index) {
            Some(theme.accent)
        } else {
            highlight.outline.filter(|_| lit)
        };
        div()
            .id(("saved-chat", index))
            .role(Role::MenuItem)
            .aria_label(row.title.clone())
            .flex_none()
            .w_full()
            .h(CHATS_MENU.row_height)
            .px(CHATS_MENU.row_padding)
            .flex()
            .items_center()
            .gap(CHATS_MENU.row_padding)
            .rounded(theme.corner(|corners| corners.menu_item, theme.sizes.app_menu.row_radius))
            .border_1()
            .border_color(outline.unwrap_or_else(|| gpui::transparent_black().into()))
            .when(lit, |row| row.bg(highlight.hover))
            .active(move |row| row.bg(highlight.pressed))
            .text_size(theme.scale_font(theme.typography.size))
            .on_hover(cx.listener(move |menu, hovered, window, cx| {
                menu.hover(index, *hovered, window, cx);
            }))
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.choose(index, window, cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(theme.scale_font(theme.typography.size_small))
                    .text_color(theme.search.description)
                    .child(row.detail.clone()),
            )
    }
}

impl MenuBody for ChatsMenu {
    fn label(&self) -> SharedString {
        kr_i18n::t!("assistant-saved-chats")
    }

    fn extent(&self, _: &App) -> Size<Pixels> {
        let rows = self.rows.len().min(CHATS_MENU.visible_rows);
        #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
        let rows = rows as f32;
        size(CHATS_MENU.width, CHATS_MENU.row_height * rows)
    }

    fn count(&self) -> usize {
        self.rows.len()
    }

    fn current(&self) -> Option<usize> {
        self.current
    }

    fn step(&self, from: usize, key: &str) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        Some(match key {
            "down" if from < last => from + 1,
            "down" | "home" => 0,
            "up" => from.checked_sub(1).unwrap_or(last),
            "end" => last,
            _ => return None,
        })
    }

    fn choice(&self, index: usize) -> Option<BarChoice> {
        Some(BarChoice::Chat(self.rows.get(index)?.id))
    }

    fn reveal(&self, index: usize) {
        self.scroll.scroll_to_item(index);
    }

    fn render(&self, cursor: Option<usize>, cx: &Context<BarMenuView>) -> AnyElement {
        let rows = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.render_row(index, row, cursor == Some(index), cx));
        div()
            .id("saved-chats")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .into_any_element()
    }
}

//! What an empty chat offers: ways to connect the assistant at first, then
//! ready questions and the last chats.

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Role, SharedString, div};
use kr_core::model::{agent::ChatRow, suggestions::Suggestion};
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconSurface, IconView,
    tokens::chat_panel::CHAT_PANEL,
};

use crate::{
    ShellSession, assistant::provider_tile::ProviderTile, command_bar::chat_rows::row_icon,
};

/// One offer, which does its thing with a click.
pub(super) fn offer(
    index: usize,
    row: &Suggestion,
    session: &Entity<ShellSession>,
    cx: &App,
) -> Option<AnyElement> {
    let act = row.chat?;
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    let text = SharedString::from(row.contents.clone());
    let detail = SharedString::from(row.description.clone());
    // What a provider needs is worth a line of its own.
    let tall = matches!(act, ChatRow::Connect(_)) && !detail.is_empty();
    let small = |detail: SharedString| {
        div()
            .truncate()
            .text_size(theme.scale_font(theme.typography.size_small))
            .text_color(theme.search.description)
            .child(detail)
    };
    let question = row.contents.clone();
    let session = session.clone();
    let button = div()
        .id(("chat-offer", index))
        .role(Role::Button)
        .aria_label(text.clone())
        .relative()
        .w_full()
        .h(if tall {
            CHAT_PANEL.offer_height_tall
        } else {
            CHAT_PANEL.offer_height
        })
        .px(CHAT_PANEL.offer_padding)
        .flex()
        .items_center()
        .gap(CHAT_PANEL.offer_gap)
        .rounded(radius)
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .pressed(theme.palette.button_pressed),
        )
        .child(
            div().flex_none().child(match &row.provider {
                Some(provider) => ProviderTile::of_mark(provider).render(CHAT_PANEL.offer_icon, cx),
                None => IconView::new(Icon::Role(row_icon(act)))
                    .size(CHAT_PANEL.offer_icon)
                    .color(theme.search.text)
                    .surface(IconSurface::Menu)
                    .into_any_element(),
            }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(text))
                .when(tall, |lines| lines.child(small(detail.clone()))),
        )
        .when(!tall && !detail.is_empty(), |line| {
            line.child(small(detail).flex_none())
        })
        .on_click(move |_, _, cx| {
            session.update(cx, |session, cx| session.take_chat_row(act, &question, cx));
            cx.stop_propagation();
        });
    Some(FocusStop::new(button, radius).inset().into_any_element())
}

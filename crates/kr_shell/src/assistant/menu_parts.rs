//! What the assistant's menus have in common: a search field on top, and rows
//! that light up under the pointer and the arrow keys.

use gpui::prelude::*;
use gpui::{App, Div, ElementId, Entity, Role, SharedString, Stateful, div};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, TextInput, TextInputVariant,
    tokens::model_picker::MODEL_PICKER,
};

/// A search field that reports each change of its text.
pub(crate) fn search_field(
    id: &'static str,
    label: SharedString,
    changed: impl Fn(String, &mut App) + 'static,
    cx: &mut App,
) -> Entity<TextInput> {
    let ink = cx.theme().palette.text;
    let quiet = cx.theme().search.description;
    cx.new(|cx| {
        let mut field = TextInput::new(id, label.clone(), cx);
        field.set_variant(TextInputVariant::Bare, cx);
        field.set_ink(Some(ink), Some(quiet), cx);
        field.set_placeholder(label, cx);
        field.on_change(move |text, _, cx| changed(text.to_owned(), cx));
        field
    })
}

/// The field's row at the top of a menu. `typing` colours the line under it.
pub(crate) fn search_row(field: impl IntoElement, typing: bool, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .h(MODEL_PICKER.heading_height)
        .mx(MODEL_PICKER.column_padding + MODEL_PICKER.row_padding)
        .flex()
        .items_center()
        .gap(MODEL_PICKER.row_gap)
        .border_b_1()
        .border_color(if typing {
            theme.accent
        } else {
            theme.palette.separator
        })
        .child(
            IconView::new(Icon::Role(IconRole::Search))
                .size(MODEL_PICKER.icon_size)
                .color(theme.search.description)
                .surface(IconSurface::Menu),
        )
        .child(div().flex_1().min_w_0().child(field))
}

/// A control of a menu. `lit` is where the pointer or the arrow keys are.
pub(crate) fn menu_control(
    id: ElementId,
    role: Role,
    label: SharedString,
    lit: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let highlight = theme.menu_highlight();
    let outline = highlight.outline.filter(|_| lit);
    div()
        .id(id)
        .role(role)
        .aria_label(label)
        .rounded(theme.corner(|corners| corners.menu_item, theme.sizes.app_menu.row_radius))
        .border_1()
        .border_color(outline.unwrap_or_else(|| gpui::transparent_black().into()))
        .when(lit, |control| control.bg(highlight.hover))
        .active(move |control| control.bg(highlight.pressed))
}

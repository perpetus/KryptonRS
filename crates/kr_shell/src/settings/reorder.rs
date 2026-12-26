//! The parts shared by Settings lists whose rows can be dragged into a new order.

use gpui::prelude::*;
use gpui::{AnyElement, Div, ElementId, Stateful, div, px};
use kr_ui::{
    Icon, IconRole, IconView,
    tokens::{settings::SETTINGS, workspace::CONTAINERS},
};

use super::style::SettingsStyle;

/// A dragged row, the place it came from and the place it would take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowDrag<K> {
    pub row: K,
    pub from: usize,
    pub to: usize,
}

/// The grip a row is dragged by. The caller adds the press handler.
pub(crate) fn drag_grip(id: impl Into<ElementId>, style: SettingsStyle) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(20.0))
        .h(CONTAINERS.swatch_size)
        .flex()
        .items_center()
        .justify_center()
        .child(
            IconView::new(Icon::Role(IconRole::LayoutRows))
                .size(px(12.0))
                .color(style.secondary),
        )
}

/// The line on the row at `index` when the dragged row would land there. The
/// row takes that exact place, so the line is below it on the way down and
/// above it on the way up.
pub(crate) fn drop_line(
    index: usize,
    from: usize,
    to: usize,
    style: SettingsStyle,
) -> Option<AnyElement> {
    (index == to && from != to).then(|| {
        div()
            .absolute()
            .left(SETTINGS.row_inset)
            .right(SETTINGS.row_inset)
            .h(px(2.0))
            .bg(style.accent)
            .map(|line| {
                if to > from {
                    line.bottom_0()
                } else {
                    line.top_0()
                }
            })
            .into_any_element()
    })
}

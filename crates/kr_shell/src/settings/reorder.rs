//! The parts shared by Settings lists whose rows can be dragged into a new order.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, ElementId, Rgba, Stateful, Window, div, px};
use kr_ui::{ActiveTheme as _, tokens::workspace::CONTAINERS};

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
        .child(GripDots {
            ink: style.secondary,
        })
}

/// The grip's symbol, from the font that the system's symbols come from.
#[derive(IntoElement)]
struct GripDots {
    ink: Rgba,
}

impl RenderOnce for GripDots {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const DOTS: &str = "\u{E76F}";
        div()
            .font_family(cx.theme().typography.icon_family.clone())
            .text_size(CONTAINERS.glyph_size)
            .line_height(CONTAINERS.glyph_size)
            .text_color(self.ink)
            .child(DOTS)
    }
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
            .left(style.row_inset)
            .right(style.row_inset)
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

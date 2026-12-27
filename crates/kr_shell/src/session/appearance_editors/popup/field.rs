//! WinUI's default `TextBox` look around a bare input, with its header.

use gpui::prelude::*;
use gpui::{AnyElement, Entity, Pixels, SharedString, div};
use kr_ui::{Appearance, TextInput, Theme, tokens::boost_editor::text_box};

pub(super) fn text_box(
    input: &Entity<TextInput>,
    header: Option<SharedString>,
    height: Option<Pixels>,
    theme: &Theme,
) -> AnyElement {
    let dark = theme.appearance == Appearance::Dark;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(text_box::HEADER_GAP)
        .when_some(header, |field, header| {
            field.child(div().text_size(text_box::HEADER_SIZE).child(header))
        })
        .child(
            div()
                .flex()
                .items_center()
                .min_h(text_box::MIN_HEIGHT)
                .when_some(height, |field, height| field.h(height).items_start())
                .pl(text_box::PADDING_LEFT)
                .pr(text_box::PADDING_RIGHT)
                .rounded(theme.corner(|corners| corners.field, text_box::RADIUS))
                .border_1()
                .border_color(if dark {
                    text_box::STROKE_DARK
                } else {
                    text_box::STROKE_LIGHT
                })
                .bg(if dark {
                    text_box::FILL_DARK
                } else {
                    text_box::FILL_LIGHT
                })
                .text_size(text_box::TEXT_SIZE)
                .child(input.clone()),
        )
        .into_any_element()
}

//! The button at the end of the search field that says what Tab does.

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Pixels, Role, Window, div};
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill,
    tokens::{chat_bar::CHAT_BAR, search::OVERLAY},
};

/// The button for a card `card_width` wide. A narrow one has no room for it.
pub(super) fn ask_hint(
    card_width: Pixels,
    input_height: Pixels,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    if card_width < CHAT_BAR.hint_minimum_width {
        return None;
    }
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    let label = kr_i18n::t!("assistant-ask-ai");
    let button = div()
        .id("command-bar-ask")
        .role(Role::Button)
        .aria_label(label.clone())
        .relative()
        .flex_none()
        .h(CHAT_BAR.button_height.min(input_height))
        .ml(OVERLAY.icon_gap)
        .px(CHAT_BAR.button_gap)
        .flex()
        .items_center()
        .gap(CHAT_BAR.button_gap)
        .rounded(radius)
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.search.description)
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .pressed(theme.palette.button_pressed),
        )
        .child(
            div()
                .px(CHAT_BAR.key_padding)
                .rounded(CHAT_BAR.key_radius)
                .border_1()
                .border_color(theme.palette.separator)
                .child(kr_i18n::t!("assistant-tab-key")),
        )
        .child(label)
        .on_click(on_click);
    Some(FocusStop::new(button, radius).inset().into_any_element())
}

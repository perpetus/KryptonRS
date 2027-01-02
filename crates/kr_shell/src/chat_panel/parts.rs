//! What the chat's parts share: their ground, the cards on it, and buttons.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, ElementId, Role, SharedString, Stateful, Toggled, Window, div, px,
};
use kr_core::layout::shell_layout::ShellLayout;
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconRole, IconSurface, IconView,
    tokens::{chat_panel::CHAT_PANEL, search::OVERLAY},
};

use crate::{ChatPart, chrome::content_dialog::dialog_button};

/// The chat's plain background, with the corners of the page card.
pub(super) fn ground(part: ChatPart, layout: &ShellLayout, cx: &App) -> Div {
    let theme = cx.theme();
    let radius = px(layout.card_radius);
    let ground = div()
        .size_full()
        .relative()
        .overflow_hidden()
        .bg(theme.palette.page_background)
        .font_family(theme.typography.family.clone())
        .text_size(theme.scale_font(theme.typography.size))
        .text_color(theme.search.input);
    match part {
        // A toolbar that is joined to the page leaves it no upper corners.
        ChatPart::Top if layout.seamless_toolbar => ground,
        ChatPart::Top => ground.rounded_t(radius),
        ChatPart::Bottom => ground.rounded_b(radius),
        ChatPart::Edge => ground,
    }
}

/// A card at the question, which looks like the search bar.
pub(super) fn card(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .relative()
        .rounded(theme.resolve_radius(theme.radii.overlay))
        .bg(theme.search.background)
        .border(OVERLAY.border_width)
        .border_color(theme.search.border)
}

/// The icon and the title of a card that waits for the user.
pub(super) fn card_heading(icon: IconRole, title: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .flex()
        .gap(CHAT_PANEL.card_gap)
        .child(
            div().flex_none().pt(px(1.0)).child(
                IconView::new(Icon::Role(icon))
                    .size(CHAT_PANEL.card_icon)
                    .color(theme.accent)
                    .surface(IconSurface::Menu),
            ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
}

/// Smaller text that explains what is above it.
pub(super) fn note(text: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.search.description)
        .child(text)
}

/// Text that comes from a page or a program, set apart from Krypton's own.
pub(super) fn quoted(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .p(CHAT_PANEL.inset_padding)
        .rounded(theme.resolve_radius(theme.radii.button))
        .bg(theme.palette.button_hover)
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.search.text)
}

/// One of a card's commands.
pub(super) fn command(
    id: &'static str,
    label: SharedString,
    primary: bool,
    enabled: bool,
    press: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.corner(|corners| corners.button, theme.radii.button);
    let button = dialog_button(id, label, primary, enabled, theme).when(enabled, |button| {
        button.on_click(move |_, window, cx| {
            press(window, cx);
            cx.stop_propagation();
        })
    });
    FocusStop::new(button, radius).inset().into_any_element()
}

/// One of a few choices next to each other.
pub(super) fn choice(
    id: impl Into<ElementId>,
    label: SharedString,
    picked: bool,
    press: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    let border = if picked {
        theme.accent
    } else {
        theme.search.border
    };
    let button = div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_toggled(if picked {
            Toggled::True
        } else {
            Toggled::False
        })
        .relative()
        .flex_auto()
        .min_w_0()
        .h(CHAT_PANEL.choice_height)
        .px(CHAT_PANEL.chip_padding)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .border_1()
        .border_color(border)
        .text_size(theme.scale_font(theme.typography.size_small))
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .pressed(theme.palette.button_pressed),
        )
        .child(div().truncate().child(label))
        .on_click(move |_, window, cx| {
            press(window, cx);
            cx.stop_propagation();
        });
    FocusStop::new(button, radius).inset().into_any_element()
}

/// Text that does something, among a card's own text.
pub(super) fn link(id: &'static str, label: SharedString, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .relative()
        .flex_none()
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.search.url)
        .hover(Styled::underline)
        .child(label)
}

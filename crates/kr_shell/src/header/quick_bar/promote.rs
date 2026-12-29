//! The split "Open in" button: a Space chooser beside the button that moves
//! the page to a full window (`chrome_header.cpp:737-838, 963-1005`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, FontWeight, HighlightStyle, Pixels, Rgba, Role, SharedString, StyledText,
    canvas, div,
};
use kr_core::model::menu::MenuKind;
use kr_i18n::t;
use kr_ui::{
    FocusStop, HoverFill, Icon, IconRole, IconView, Theme, tokens::settings::QUICK_WINDOW,
};

use super::{QuickHost, QuickPalette, with_tooltip};

/// Stands in for the Space while its sentence is split around it, so a Space
/// named like a word of the sentence can't be taken for the argument.
const SPACE_MARK: &str = "\u{FFFC}";

/// What the button says.
pub(super) struct PromoteLabel {
    /// The Space's whole name, empty when the browser gave none.
    pub(super) name: SharedString,
    /// A shorter name to show, when there is one.
    pub(super) short_name: SharedString,
    pub(super) shortcut: SharedString,
    /// Whether the browser sent the window's context, which the chooser needs.
    pub(super) chooser: bool,
}

/// A button's bounds, recorded in prepaint for the menu it opens.
pub(super) type Anchor = Rc<Cell<Bounds<Pixels>>>;

pub(super) fn anchor_probe(anchor: &Anchor) -> impl IntoElement + use<> {
    let anchor = Rc::clone(anchor);
    canvas(move |bounds, _, _| anchor.set(bounds), |_, (), _, _| {})
        .absolute()
        .inset_0()
}

pub(super) fn render(
    host: &QuickHost,
    label: PromoteLabel,
    max_width: Pixels,
    palette: &QuickPalette,
    theme: &Theme,
) -> AnyElement {
    let radius = theme.corner(|corners| corners.address, QUICK_WINDOW.radius);
    let chooser = label.chooser;
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(QUICK_WINDOW.field_height + QUICK_WINDOW.open_extra_height)
        .max_w(max_width)
        .overflow_hidden()
        .rounded(radius)
        .border(QUICK_WINDOW.open_stroke)
        .border_color(palette.line)
        .bg(palette.surface)
        .when(chooser, |el| {
            el.child(space_chooser(host, radius, palette)).child(
                div()
                    .flex_none()
                    .w(QUICK_WINDOW.open_stroke)
                    .h_full()
                    .bg(palette.line),
            )
        })
        .child(promote_button(host, label, radius, palette, theme))
        .into_any_element()
}

fn space_chooser(host: &QuickHost, radius: Pixels, palette: &QuickPalette) -> impl IntoElement {
    const ID: &str = "quick-choose-space";
    let (hover, pressed) = (palette.hover, palette.pressed);
    let anchor = Anchor::default();
    let probe = anchor_probe(&anchor);
    let label = t!("quick-window-choose-space");
    let session = host.session.clone();
    let button = div()
        .id(ID)
        .role(Role::Button)
        .aria_label(label.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h_full()
        .w(QUICK_WINDOW.chevron_padding * 2.0 + QUICK_WINDOW.chevron_size)
        .rounded(radius)
        .child(HoverFill::button(hover, radius).pressed(pressed))
        .on_click(move |_, _, cx| {
            super::open_menu(&session, MenuKind::QuickWindowSpaces, &anchor, cx);
        })
        .child(probe)
        .child(
            div().opacity(palette.chevron_opacity).child(
                IconView::new(Icon::Role(IconRole::ChevronDown))
                    .size(QUICK_WINDOW.chevron_size)
                    .color(palette.ink),
            ),
        );
    // The pair clips, so the rectangle stays inside.
    FocusStop::new(with_tooltip(button, ID, label, &host.session), radius).inset()
}

fn promote_button(
    host: &QuickHost,
    label: PromoteLabel,
    radius: Pixels,
    palette: &QuickPalette,
    theme: &Theme,
) -> impl IntoElement {
    const ID: &str = "quick-promote";
    let (hover, pressed) = (palette.hover, palette.pressed);
    let font_size = theme.scale_font(theme.typography.size);
    let (text, full) = sentence(&label, palette.space);
    let shortcut = (!label.shortcut.is_empty()).then(|| {
        div()
            .flex_none()
            .px(QUICK_WINDOW.shortcut_padding_inline)
            .py(QUICK_WINDOW.shortcut_padding_block)
            .rounded(theme.corner(|corners| corners.small, QUICK_WINDOW.shortcut_radius))
            .bg(palette.chip)
            .text_size(font_size * QUICK_WINDOW.shortcut_scale)
            .text_color(palette.chip_ink)
            .whitespace_nowrap()
            .child(label.shortcut)
    });
    let browser = Rc::clone(&host.browser);
    let button = div()
        .id(ID)
        .role(Role::Button)
        .aria_label(full.clone())
        .relative()
        .flex()
        .flex_initial()
        .min_w_0()
        .items_center()
        .gap(QUICK_WINDOW.gap)
        .h_full()
        .pl(QUICK_WINDOW.gap)
        .pr(QUICK_WINDOW.open_outer_padding)
        .rounded(radius)
        .child(HoverFill::button(hover, radius).pressed(pressed))
        .on_click(move |_, _, cx| {
            let browser = Rc::clone(&browser);
            cx.defer(move |cx| browser.promote_quick_window(cx));
        })
        .child(
            div()
                .flex_initial()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(font_size)
                .text_color(palette.muted)
                .child(text),
        )
        .children(shortcut);
    FocusStop::new(with_tooltip(button, ID, full, &host.session), radius).inset()
}

/// "Open in" and the Space, whose shown name is bold and tinted, and the same
/// sentence with the Space's whole name.
fn sentence(label: &PromoteLabel, space: Rgba) -> (StyledText, SharedString) {
    if label.name.is_empty() {
        let text = t!("quick-window-open-in-krypton");
        return (StyledText::new(text.clone()), text);
    }
    let full = t!("quick-window-open-in", workspace = &label.name);
    let shown = if label.short_name.is_empty() {
        &label.name
    } else {
        &label.short_name
    };
    let pattern = t!("quick-window-open-in", workspace = SPACE_MARK);
    let Some((before, after)) = pattern.split_once(SPACE_MARK) else {
        return (StyledText::new(full.clone()), full);
    };
    let range = before.len()..before.len() + shown.len();
    let style = HighlightStyle {
        color: Some(space.into()),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    let text = StyledText::new(format!("{before}{shown}{after}")).with_highlights([(range, style)]);
    (text, full)
}

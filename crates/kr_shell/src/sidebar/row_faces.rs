//! What the sidebar's fixed rows show, for the rows themselves and for copies
//! that are only painted.

use gpui::{AnyElement, Div, FontWeight, Pixels, div, prelude::*};
use kr_i18n::t;
use kr_ui::{
    Icon, IconRole, IconSurface, IconView, Theme,
    tokens::chrome::{CLEAR_TABS, ICON_PACKS},
};

/// The heading over the pinned tabs, a line in the narrow sidebar.
pub(super) fn pinned_heading(icon_only: bool, theme: &Theme) -> Div {
    if icon_only {
        return line(theme).w_full();
    }
    div()
        .font_family(theme.typography.family.clone())
        .font_weight(FontWeight::MEDIUM)
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.chrome_ink.muted)
        .child(t!("sidebar-pinned"))
}

/// The New Tab row's box, still without its content.
pub(super) fn new_tab_layout(height: Pixels, icon_only: bool, theme: &Theme) -> Div {
    div()
        .relative()
        .h(height)
        .w_full()
        .flex()
        .items_center()
        .when(icon_only, Styled::justify_center)
        .when(!icon_only, |el| {
            el.gap(theme.spacing.tab_icon_gap)
                .pl(theme.spacing.tab_padding)
                .pr(theme.spacing.new_tab_padding_end)
        })
}

/// The New Tab row's icon.
pub(super) fn new_tab_icon(theme: &Theme) -> IconView {
    IconView::new(Icon::Role(IconRole::Add))
        .size(theme.spacing.icon_size)
        .color(theme.chrome_ink.icon)
        .surface(IconSurface::Chrome)
}

/// The New Tab row's label, which takes the room between the icons.
pub(super) fn new_tab_label(theme: &Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .font_family(theme.typography.family.clone())
        .text_size(theme.scale_font(theme.typography.size))
        .text_color(theme.chrome_ink.muted)
        .child(t!("sidebar-new-tab"))
}

/// The New Tab row without anything to press.
pub(super) fn still_new_tab(height: Pixels, icon_only: bool, theme: &Theme) -> AnyElement {
    new_tab_layout(height, icon_only, theme)
        .child(new_tab_icon(theme))
        .when(!icon_only, |el| {
            el.child(new_tab_label(theme)).child(
                div()
                    .flex_none()
                    .size(theme.spacing.close_button_size)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        IconView::new(Icon::Role(IconRole::ChevronDown))
                            .size(ICON_PACKS.tab_close_size)
                            .color(theme.chrome_ink.muted)
                            .surface(IconSurface::Chrome),
                    ),
            )
        })
        .into_any_element()
}

/// The line between two parts of the list.
pub(super) fn line(theme: &Theme) -> Div {
    div()
        .h(theme.spacing.separator_thickness)
        .bg(theme.palette.separator)
}

/// The Clear button's label, with an arrow while only idle tabs would go.
pub(super) fn clear_label<E: ParentElement + Styled + FluentBuilder>(
    button: E,
    idle: bool,
    theme: &Theme,
) -> E {
    button
        .flex_none()
        .flex()
        .items_center()
        .gap(CLEAR_TABS.gap)
        .pl(CLEAR_TABS.padding_start)
        .pr(CLEAR_TABS.padding_end)
        .font_family(theme.typography.family.clone())
        .font_weight(FontWeight::MEDIUM)
        .text_size(theme.scale_font(CLEAR_TABS.font_size))
        .text_color(theme.palette.text)
        .child(t!("tabs-clear-tabs"))
        .when(idle, |el| {
            el.child(
                IconView::new(IconRole::ArrowDown)
                    .size(CLEAR_TABS.icon_size)
                    .surface(IconSurface::Chrome)
                    .color(theme.palette.text),
            )
        })
}

/// How the divider over the unpinned tabs looked when it was copied.
#[derive(Clone, Copy, Default)]
pub(super) struct StillDivider {
    /// Whether it offered to clear the tabs, and whether all of them were idle.
    pub(super) clear: Option<bool>,
    pub(super) icon_only: bool,
}

impl StillDivider {
    pub(super) fn render(self, theme: &Theme) -> AnyElement {
        let row = div().relative().flex().items_center().size_full();
        if self.icon_only {
            return row
                .child(line(theme).w_full().mx(theme.spacing.tab_padding))
                .into_any_element();
        }
        row.child(
            line(theme)
                .flex_1()
                .ml(theme.spacing.tab_padding)
                .mr(CLEAR_TABS.padding_end),
        )
        .children(
            self.clear.map(|idle| {
                clear_label(div(), idle, theme).opacity(CLEAR_TABS.sidebar_hover_opacity)
            }),
        )
        .into_any_element()
    }
}

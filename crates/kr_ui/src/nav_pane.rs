//! Windows 11 adaptive left navigation pane matching `settings_window.cpp`'s
//! `NavigationView` (`settings_window.cpp:105-151, 218-237, 855-874`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, IntoElement, Pixels, RenderOnce, Rgba, Role,
    SharedString, Window, div, point, px, size,
};

use crate::ActiveTheme as _;
use crate::glide::{Glide, paint_box};
use crate::icon::{IconRole, IconView};
use crate::tokens::motion::curves;
use crate::tokens::settings::SETTINGS;

/// Effective display mode computed from available width and user collapse state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavPaneMode {
    Expanded,
    Compact,
}

/// One navigation entry in [`SettingsNavPane`].
#[derive(Clone, Debug)]
pub struct NavPaneItem {
    pub id: ElementId,
    pub label: SharedString,
    pub icon: IconRole,
    pub selected: bool,
}

type NavSelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type NavActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Windows 11 Settings navigation pane (`NavigationView`).
#[derive(IntoElement)]
pub struct SettingsNavPane {
    mode: NavPaneMode,
    pane_open: bool,
    items: Vec<NavPaneItem>,
    text_color: Rgba,
    secondary_color: Rgba,
    accent_color: Rgba,
    footer: Option<AnyElement>,
    top_room: Pixels,
    on_select: Option<NavSelectHandler>,
    on_toggle_pane: Option<NavActionHandler>,
    on_double_click: Option<NavActionHandler>,
}

const INDICATOR_WIDTH: Pixels = px(3.0);
const INDICATOR_HEIGHT: Pixels = px(20.0);
const INDICATOR_RADIUS: Pixels = px(2.0);
const ITEM_MARGIN_X: Pixels = px(4.0);
const ITEM_GAP: Pixels = px(12.0);
const ITEM_PADDING_X: Pixels = px(12.0);
const HAMBURGER_SIZE: Pixels = px(40.0);

impl SettingsNavPane {
    /// Creates a navigation pane with the given display mode and items.
    #[must_use]
    pub const fn new(
        mode: NavPaneMode,
        pane_open: bool,
        items: Vec<NavPaneItem>,
        text_color: Rgba,
        secondary_color: Rgba,
        accent_color: Rgba,
    ) -> Self {
        Self {
            mode,
            pane_open,
            items,
            text_color,
            secondary_color,
            accent_color,
            footer: None,
            top_room: px(8.0),
            on_select: None,
            on_toggle_pane: None,
            on_double_click: None,
        }
    }

    /// Footer element (the Settings search box), shown only while the pane is open.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// Space above the items, for window buttons that lie over the pane.
    #[must_use]
    pub const fn top_room(mut self, room: Pixels) -> Self {
        self.top_room = room;
        self
    }

    /// Invoked with the item index when a navigation item is selected.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Invoked when the hamburger toggle button is pressed in compact mode.
    #[must_use]
    pub fn on_toggle_pane(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toggle_pane = Some(Rc::new(handler));
        self
    }

    /// Invoked when an item is double-clicked (toggles collapsed navigation).
    #[must_use]
    pub fn on_double_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_double_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SettingsNavPane {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let expanded = self.mode == NavPaneMode::Expanded && self.pane_open;
        let width = if expanded {
            SETTINGS.navigation_width
        } else {
            SETTINGS.navigation_compact_width
        };
        let hover_bg = theme.palette.button_hover;
        let (selected_bg, selected_outline) = theme.row_selection();
        let indicated = theme.pick(|style| style.navigation_bar, true);
        let item_height = theme.sizes.settings.navigation_item_height;
        let text = self.text_color;
        let accent = self.accent_color;
        let animate = theme.animations_enabled(cx);
        let duration = theme.duration(167.0);
        let on_select = self.on_select;
        let on_double = self.on_double_click;
        let on_toggle = self.on_toggle_pane;

        div()
            .flex_none()
            .w(width)
            .h_full()
            .flex()
            .flex_col()
            .pt(self.top_room)
            .pb(px(8.0))
            .when(!expanded, |el| {
                el.child(
                    div()
                        .id("settings-nav-toggle")
                        .role(Role::Button)
                        .w(HAMBURGER_SIZE)
                        .h(HAMBURGER_SIZE)
                        .mx(px(8.0))
                        .mb(px(4.0))
                        .rounded(theme.corner(|corners| corners.row, SETTINGS.card_radius))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            if let Some(handler) = &on_toggle {
                                handler(window, cx);
                            }
                        })
                        .child(
                            IconView::new(IconRole::Sidebar)
                                .size(theme.sizes.settings.navigation_icon_size)
                                .color(self.secondary_color),
                        ),
                )
            })
            .child(
                div()
                    .id("settings-nav-items")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(self.items.into_iter().enumerate().map(|(idx, item)| {
                        let on_click = on_select.clone();
                        let on_dbl = on_double.clone();
                        let selected = item.selected;
                        div()
                            .id(item.id)
                            .role(Role::Tab)
                            .aria_label(item.label.clone())
                            .relative()
                            .mx(ITEM_MARGIN_X)
                            .min_h(item_height)
                            .px(ITEM_PADDING_X)
                            .rounded(theme.corner(|corners| corners.row, SETTINGS.card_radius))
                            .flex()
                            .items_center()
                            .when(!expanded, Styled::justify_center)
                            .gap(ITEM_GAP)
                            .cursor_pointer()
                            .when(selected, |el| {
                                el.bg(selected_bg)
                                    .when_some(selected_outline, |el, outline| {
                                        el.border_1().border_color(outline)
                                    })
                            })
                            .hover(move |s| s.bg(hover_bg))
                            .active(move |s| s.opacity(0.85))
                            .on_click(move |event: &ClickEvent, window, cx| {
                                if event.click_count() >= 2 {
                                    if let Some(handler) = &on_dbl {
                                        handler(window, cx);
                                    }
                                } else if let Some(handler) = &on_click {
                                    handler(idx, window, cx);
                                }
                            })
                            .when(selected && indicated, |el| {
                                let mut indicator = div()
                                    .absolute()
                                    .left_0()
                                    .top((item_height - INDICATOR_HEIGHT) * 0.5)
                                    .w(INDICATOR_WIDTH)
                                    .h(INDICATOR_HEIGHT)
                                    .rounded(INDICATOR_RADIUS)
                                    .bg(accent);
                                if animate {
                                    let style = indicator.style().clone();
                                    el.child(Glide::new(
                                        ("settings-nav-ind", idx),
                                        duration,
                                        curves::ICON_PACK_SWAP.easing(),
                                        move |progress, area, window, cx| {
                                            let height = INDICATOR_HEIGHT * progress;
                                            let at = Bounds::new(
                                                point(px(0.0), (item_height - height) * 0.5),
                                                size(INDICATOR_WIDTH, height),
                                            );
                                            paint_box(&style, at, area, window, cx);
                                        },
                                    ))
                                } else {
                                    el.child(indicator)
                                }
                            })
                            .child(
                                IconView::new(item.icon)
                                    .size(theme.sizes.settings.navigation_icon_size)
                                    .color(text),
                            )
                            .when(expanded, |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(theme.settings_font(SETTINGS.body_size))
                                        .text_color(text)
                                        .child(item.label),
                                )
                            })
                    })),
            )
            .when(self.pane_open, |el| {
                el.when_some(self.footer, |el, footer| {
                    el.child(div().flex_none().p(SETTINGS.search_margin).child(footer))
                })
            })
    }
}

//! Windows 11-style dropdown [`ComboBox`] control matching
//! `SettingsStyle::Dropdown` (`settings_style.hpp:47-59`).
//!
//! Renders its popup menu inside the owning window's overlay layer (never as a
//! separate OS popup HWND), so hiding a top-level window like Settings never
//! leaves a stale popup alive in global popup scans or steals activation on
//! hide (AGENTS.md "Hidden windows and stale popups").

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, App, ClickEvent, ElementId, FocusHandle, IntoElement,
    KeyDownEvent, Pixels, RenderOnce, Rgba, Role, SharedString, Window, div, px,
};

use crate::ActiveTheme as _;
use crate::icon::{IconRole, IconView};
use crate::tokens::motion::curves;
use crate::tokens::settings::SETTINGS;

type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ToggleOpenHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const CHEVRON_SIZE: Pixels = px(12.0);
const ITEM_HEIGHT: Pixels = px(32.0);
const ITEM_PADDING_X: Pixels = px(10.0);
const POPUP_GAP: Pixels = px(4.0);
const POPUP_PADDING_Y: Pixels = px(4.0);
const ACCENT_BAR_W: Pixels = px(3.0);
const ACCENT_BAR_H: Pixels = px(16.0);
const ACCENT_BAR_RADIUS: Pixels = px(2.0);

/// One option row inside a [`ComboBox`].
#[derive(Clone, Debug)]
pub struct ComboBoxItem {
    /// Display text for the option (or section header when `selectable == false`).
    pub label: SharedString,
    /// Optional font family preview override (used by the interface font picker).
    pub font_family: Option<SharedString>,
    /// Disabled/header items render muted and cannot be chosen.
    pub selectable: bool,
}

impl ComboBoxItem {
    /// Creates a normal selectable option.
    #[must_use]
    pub fn option(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            font_family: None,
            selectable: true,
        }
    }

    /// Creates a selectable option rendered in its own `font_family`.
    #[must_use]
    pub fn with_font(label: impl Into<SharedString>, family: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            font_family: Some(family.into()),
            selectable: true,
        }
    }

    /// Creates a non-selectable section header row inside the dropdown list.
    #[must_use]
    pub fn header(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            font_family: None,
            selectable: false,
        }
    }
}

/// Windows 11-style dropdown selector (`ComboBox`).
#[derive(IntoElement)]
pub struct ComboBox {
    id: ElementId,
    label: SharedString,
    items: Vec<ComboBoxItem>,
    selected: Option<usize>,
    open: bool,
    enabled: bool,
    width: Pixels,
    max_dropdown_height: Pixels,
    surface_color: Option<Rgba>,
    border_color: Option<Rgba>,
    text_color: Option<Rgba>,
    secondary_color: Option<Rgba>,
    focus_handle: Option<FocusHandle>,
    on_toggle_open: Option<ToggleOpenHandler>,
    on_select: Option<SelectHandler>,
}

impl ComboBox {
    /// Creates a combo box with stable `id`, accessible `label`, and `items`.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        items: Vec<ComboBoxItem>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            items,
            selected: None,
            open: false,
            enabled: true,
            width: SETTINGS.dropdown_width,
            max_dropdown_height: SETTINGS.dropdown_max_height,
            surface_color: None,
            border_color: None,
            text_color: None,
            secondary_color: None,
            focus_handle: None,
            on_toggle_open: None,
            on_select: None,
        }
    }

    /// Sets the currently selected item index.
    #[must_use]
    pub const fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// Sets whether the dropdown list is currently expanded.
    #[must_use]
    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Enables or disables opening and selection.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Overrides the faceplate width (defaults to `SETTINGS.dropdown_width`).
    #[must_use]
    pub const fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Overrides the maximum dropdown list height (defaults to `SETTINGS.dropdown_max_height`).
    #[must_use]
    pub const fn max_dropdown_height(mut self, height: Pixels) -> Self {
        self.max_dropdown_height = height;
        self
    }

    /// Overrides the surface background colour.
    #[must_use]
    pub const fn surface_color(mut self, color: Rgba) -> Self {
        self.surface_color = Some(color);
        self
    }

    /// Overrides the border stroke colour.
    #[must_use]
    pub const fn border_color(mut self, color: Rgba) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Overrides the primary text colour.
    #[must_use]
    pub const fn text_color(mut self, color: Rgba) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Overrides the muted/secondary text colour.
    #[must_use]
    pub const fn secondary_color(mut self, color: Rgba) -> Self {
        self.secondary_color = Some(color);
        self
    }

    /// Attaches an external [`FocusHandle`].
    #[must_use]
    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus_handle = Some(handle);
        self
    }

    /// Invoked when the user opens or closes the dropdown list.
    #[must_use]
    pub fn on_toggle_open(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_open = Some(Rc::new(handler));
        self
    }

    /// Invoked with the selected item index.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ComboBox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let surface = self.surface_color.unwrap_or(theme.palette.overlay);
        let border = self.border_color.unwrap_or(theme.palette.overlay_border);
        let text = self.text_color.unwrap_or(theme.palette.text);
        let secondary = self.secondary_color.unwrap_or(theme.palette.text_muted);
        let accent = theme.accent;
        let hover_bg = theme.palette.button_hover;
        let selected_bg = theme.palette.tab_active;

        let selected_label = self
            .selected
            .and_then(|idx| self.items.get(idx))
            .map_or_default(|item| item.label.clone());

        let enabled = self.enabled;
        let open = self.open && enabled;
        let on_toggle_click = self.on_toggle_open.clone();
        let on_toggle_key = self.on_toggle_open.clone();
        let on_select_key = self.on_select.clone();
        let selectable_indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| item.selectable.then_some(idx))
            .collect();
        let current_selected = self.selected;
        let item_id_prefix = format!("{:?}", self.id);

        let faceplate = div()
            .id(self.id)
            .role(Role::ComboBox)
            .aria_label(self.label)
            .when_some(self.focus_handle, |el, handle| el.track_focus(&handle))
            .flex_none()
            .w(self.width)
            .min_h(SETTINGS.button_min_height)
            .px(SETTINGS.button_padding_inline)
            .py(SETTINGS.button_padding_block)
            .rounded(SETTINGS.card_radius)
            .border(SETTINGS.border_width)
            .border_color(if open { accent } else { border })
            .bg(surface)
            .flex()
            .items_center()
            .justify_between()
            .gap(SETTINGS.row_gap)
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if let Some(handler) = &on_toggle_click {
                            handler(!open, window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" if open => {
                                cx.stop_propagation();
                                if let Some(handler) = &on_toggle_key {
                                    handler(false, window, cx);
                                }
                            }
                            "enter" | "space" => {
                                cx.stop_propagation();
                                if let Some(handler) = &on_toggle_key {
                                    handler(!open, window, cx);
                                }
                            }
                            "down" | "up" => {
                                cx.stop_propagation();
                                if selectable_indices.is_empty() {
                                    return;
                                }
                                let pos = current_selected
                                    .and_then(|sel| {
                                        selectable_indices.iter().position(|&idx| idx == sel)
                                    })
                                    .unwrap_or(0);
                                let next_pos = if event.keystroke.key == "down" {
                                    (pos + 1) % selectable_indices.len()
                                } else {
                                    (pos + selectable_indices.len() - 1) % selectable_indices.len()
                                };
                                if let Some(&next_idx) = selectable_indices.get(next_pos)
                                    && let Some(handler) = &on_select_key
                                {
                                    handler(next_idx, window, cx);
                                }
                            }
                            _ => {}
                        }
                    })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(theme.scale_font(SETTINGS.body_size))
                    .text_color(text)
                    .child(selected_label),
            )
            .child(
                IconView::new(IconRole::ChevronDown)
                    .size(CHEVRON_SIZE)
                    .color(secondary)
                    .rotation(gpui::radians(if open { std::f32::consts::PI } else { 0.0 })),
            );

        let on_select = self.on_select;
        let on_toggle_item = self.on_toggle_open;
        let animate_open = theme.animations_enabled(cx);
        let open_duration = theme.duration(167.0);
        let dropdown = open.then(|| {
            let popup = div()
                .id(SharedString::from(format!("{item_id_prefix}-popup")))
                .absolute()
                .top(SETTINGS.button_min_height + POPUP_GAP)
                .right_0()
                .min_w(self.width)
                .max_h(self.max_dropdown_height)
                .overflow_y_scroll()
                .py(POPUP_PADDING_Y)
                .rounded(SETTINGS.card_radius)
                .border(SETTINGS.border_width)
                .border_color(border)
                .bg(surface)
                .children(self.items.into_iter().enumerate().map(|(idx, item)| {
                    let is_selected = self.selected == Some(idx);
                    if !item.selectable {
                        return div()
                            .id(SharedString::from(format!("{item_id_prefix}-hdr-{idx}")))
                            .w_full()
                            .px(ITEM_PADDING_X)
                            .py(px(6.0))
                            .text_size(theme.scale_font(SETTINGS.description_size))
                            .text_color(secondary)
                            .child(item.label)
                            .into_any_element();
                    }
                    let on_select = on_select.clone();
                    let on_toggle = on_toggle_item.clone();
                    div()
                        .id(SharedString::from(format!("{item_id_prefix}-opt-{idx}")))
                        .role(Role::MenuItem)
                        .aria_label(item.label.clone())
                        .relative()
                        .w_full()
                        .min_h(ITEM_HEIGHT)
                        .px(ITEM_PADDING_X)
                        .mx(px(4.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .when(is_selected, |el| el.bg(selected_bg))
                        .hover(move |s| s.bg(hover_bg))
                        .active(move |s| s.opacity(0.85))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            if let Some(handler) = &on_toggle {
                                handler(false, window, cx);
                            }
                            if let Some(handler) = &on_select {
                                handler(idx, window, cx);
                            }
                        })
                        .when(is_selected, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top((ITEM_HEIGHT - ACCENT_BAR_H) * 0.5)
                                    .w(ACCENT_BAR_W)
                                    .h(ACCENT_BAR_H)
                                    .rounded(ACCENT_BAR_RADIUS)
                                    .bg(accent),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(theme.scale_font(SETTINGS.body_size))
                                .text_color(text)
                                .when_some(item.font_family, Styled::font_family)
                                .child(item.label),
                        )
                        .into_any_element()
                }));
            if animate_open {
                popup
                    .with_animation(
                        SharedString::from(format!("{item_id_prefix}-popup-open")),
                        Animation::new(open_duration).with_easing(curves::ICON_PACK_SWAP.easing()),
                        |el, delta| {
                            el.opacity(delta).top(
                                SETTINGS.button_min_height + POPUP_GAP - px(6.0 * (1.0 - delta)),
                            )
                        },
                    )
                    .into_any_element()
            } else {
                popup.into_any_element()
            }
        });

        div()
            .relative()
            .flex_none()
            .child(faceplate)
            .when_some(dropdown, ParentElement::child)
    }
}

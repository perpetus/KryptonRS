//! Windows 11-style dropdown [`ComboBox`] control matching
//! `SettingsStyle::Dropdown` (`settings_style.hpp:47-59`).
//!
//! The dropdown is an owned popup, anchored to the measured faceplate.

pub mod popup;

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, ElementId, FocusHandle, IntoElement, KeyDownEvent, Pixels, RenderOnce, Rgba,
    Role, SharedString, Window, canvas, div, px,
};

use crate::ActiveTheme as _;
use crate::icon::{IconRole, IconView};
use crate::tokens::settings::SETTINGS;

type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ToggleOpenHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const CHEVRON_SIZE: Pixels = px(12.0);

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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let issued = window.use_keyed_state(
            SharedString::from(format!("{:?}-popup-issued", self.id)),
            cx,
            |_, cx| (Rc::new(Cell::new(false)), cx.focus_handle()),
        );
        let (issued, default_focus) = issued.read(cx);
        let issued = Rc::clone(issued);
        let focus = self.focus_handle.unwrap_or_else(|| default_focus.clone());
        let click_focus = focus.clone();
        let theme = cx.theme();
        let surface = self.surface_color.unwrap_or(theme.palette.overlay);
        let border = self.border_color.unwrap_or(theme.palette.overlay_border);
        let text = self.text_color.unwrap_or(theme.palette.text);
        let secondary = self.secondary_color.unwrap_or(theme.palette.text_muted);
        let accent = theme.accent;
        let paint = theme.button_paint(surface, border);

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

        let faceplate = div()
            .id(self.id)
            .role(Role::ComboBox)
            .aria_label(self.label)
            .track_focus(&focus)
            .tab_stop(enabled)
            .flex_none()
            .w(self.width)
            .min_h(theme.sizes.settings.button_min_height)
            .px(theme.sizes.settings.button_padding_inline)
            .py(SETTINGS.button_padding_block)
            .rounded(theme.corner(|corners| corners.button, SETTINGS.card_radius))
            .border(SETTINGS.border_width)
            .border_color(if open { accent } else { paint.border })
            .bg(paint.rest)
            .flex()
            .items_center()
            .justify_between()
            .gap(SETTINGS.row_gap)
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(move |s| {
                        let s = s.bg(paint.hover);
                        match paint.hover_border {
                            Some(border) => s.border_color(border),
                            None => s,
                        }
                    })
                    .when_some(paint.pressed, |el, pressed| {
                        el.active(move |s| s.bg(pressed))
                    })
                    .on_click(move |_: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        click_focus.focus(window, cx);
                        if open {
                            popup::close_owned_dropdown(window, cx);
                        }
                        if let Some(handler) = &on_toggle_click {
                            handler(!open, window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" if open => {
                                cx.stop_propagation();
                                popup::close_owned_dropdown(window, cx);
                                if let Some(handler) = &on_toggle_key {
                                    handler(false, window, cx);
                                }
                            }
                            "enter" | "space" => {
                                cx.stop_propagation();
                                if open {
                                    popup::close_owned_dropdown(window, cx);
                                }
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
                    .text_size(theme.settings_font(SETTINGS.body_size))
                    .text_color(text)
                    .child(selected_label),
            )
            .child(
                IconView::new(IconRole::ChevronDown)
                    .size(CHEVRON_SIZE)
                    .color(secondary)
                    .rotation(gpui::radians(if open { std::f32::consts::PI } else { 0.0 })),
            );

        if !open {
            issued.set(false);
        }
        let overlay = open.then(|| {
            let request = popup::Request {
                items: self.items,
                selected: self.selected,
                maximum_height: self.max_dropdown_height,
                on_select: self.on_select,
                on_toggle: self.on_toggle_open,
            };
            canvas(
                move |bounds, window, _| {
                    if !issued.replace(true) {
                        window.on_next_frame(move |window, cx| {
                            popup::open(window, bounds, request, cx);
                        });
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        });
        div()
            .relative()
            .flex_none()
            .child(faceplate)
            .children(overlay)
    }
}

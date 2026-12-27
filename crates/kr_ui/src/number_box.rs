//! Compact Windows 11-style [`NumberBox`] with decrement/increment steppers
//! (matching `sidebar_width_.SpinButtonPlacementMode(Compact)` in
//! `settings_appearance.cpp:393-394`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, ElementId, Entity, IntoElement, KeyDownEvent, Pixels, RenderOnce, Rgba, Role,
    SharedString, Window, div, px,
};

use crate::ActiveTheme as _;
use crate::icon::{IconRole, IconView};
use crate::text_input::TextInput;
use crate::tokens::settings::SETTINGS;

type ValueHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

const FIELD_WIDTH: Pixels = px(120.0);
const STEP_BTN_WIDTH: Pixels = px(28.0);
const CHEVRON_SIZE: Pixels = px(10.0);

/// Numeric input with compact inline decrement/increment buttons.
#[derive(IntoElement)]
pub struct NumberBox {
    id: ElementId,
    label: SharedString,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    enabled: bool,
    input: Entity<TextInput>,
    surface_color: Option<Rgba>,
    border_color: Option<Rgba>,
    text_color: Option<Rgba>,
    secondary_color: Option<Rgba>,
    on_change: Option<ValueHandler>,
}

impl NumberBox {
    /// Creates a numeric spin box backed by an existing [`TextInput`] entity.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        input: Entity<TextInput>,
        value: f32,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value,
            min: 0.0,
            max: f32::MAX,
            step: 1.0,
            enabled: true,
            input,
            surface_color: None,
            border_color: None,
            text_color: None,
            secondary_color: None,
            on_change: None,
        }
    }

    /// Sets the inclusive `[min, max]` range.
    #[must_use]
    pub const fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// Sets the increment/decrement step size.
    #[must_use]
    pub const fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// Enables or disables editing and stepping.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Overrides the surface background colour.
    #[must_use]
    pub const fn surface_color(mut self, color: Rgba) -> Self {
        self.surface_color = Some(color);
        self
    }

    /// Overrides the border colour.
    #[must_use]
    pub const fn border_color(mut self, color: Rgba) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Overrides the text colour.
    #[must_use]
    pub const fn text_color(mut self, color: Rgba) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Overrides the stepper icon colour.
    #[must_use]
    pub const fn secondary_color(mut self, color: Rgba) -> Self {
        self.secondary_color = Some(color);
        self
    }

    /// Called with the clamped numeric value when stepped or submitted.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NumberBox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let surface = self.surface_color.unwrap_or(theme.palette.overlay);
        let border = self.border_color.unwrap_or(theme.palette.overlay_border);
        let text = self.text_color.unwrap_or(theme.palette.text);
        let secondary = self.secondary_color.unwrap_or(theme.palette.text_muted);
        let hover_bg = theme.palette.button_hover;
        let paint = theme.field_paint(surface, border);
        let divider = theme
            .look_colors()
            .map_or(border, |colors| colors.chrome.separator);

        let enabled = self.enabled;
        let value = self.value;
        let min = self.min;
        let max = self.max.max(min);
        let step = self.step.max(0.0);
        let clamp = move |next: f32| next.clamp(min, max);

        let on_up = self.on_change.clone();
        let on_down = self.on_change.clone();
        let on_key = self.on_change;
        let id_prefix = format!("{:?}", self.id);

        div()
            .id(self.id)
            .role(Role::SpinButton)
            .aria_label(self.label)
            .flex_none()
            .w(FIELD_WIDTH)
            .min_h(theme.sizes.settings.button_min_height)
            .rounded(theme.corner(|corners| corners.field, SETTINGS.card_radius))
            .border(SETTINGS.border_width)
            .border_color(paint.border)
            .bg(paint.rest)
            .flex()
            .items_center()
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let delta = match event.keystroke.key.as_str() {
                        "up" => Some(step),
                        "down" => Some(-step),
                        _ => None,
                    };
                    if let Some(delta) = delta {
                        cx.stop_propagation();
                        if let Some(handler) = &on_key {
                            handler(clamp(value + delta), window, cx);
                        }
                    }
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.0))
                    .text_size(theme.settings_font(SETTINGS.body_size))
                    .text_color(text)
                    .child(self.input),
            )
            .child(
                div()
                    .flex_none()
                    .w(STEP_BTN_WIDTH)
                    .h(theme.sizes.settings.button_min_height)
                    .border_l(SETTINGS.border_width)
                    .border_color(divider)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-inc")))
                            .role(Role::Button)
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(enabled && value < max, |el| {
                                el.cursor_pointer().hover(move |s| s.bg(hover_bg)).on_click(
                                    move |_: &ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        if let Some(handler) = &on_up {
                                            handler(clamp(value + step), window, cx);
                                        }
                                    },
                                )
                            })
                            .child(
                                IconView::new(IconRole::ChevronDown)
                                    .size(CHEVRON_SIZE)
                                    .color(secondary)
                                    .rotation(gpui::radians(std::f32::consts::PI)),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-dec")))
                            .role(Role::Button)
                            .flex_1()
                            .border_t(SETTINGS.border_width)
                            .border_color(divider)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(enabled && value > min, |el| {
                                el.cursor_pointer().hover(move |s| s.bg(hover_bg)).on_click(
                                    move |_: &ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        if let Some(handler) = &on_down {
                                            handler(clamp(value - step), window, cx);
                                        }
                                    },
                                )
                            })
                            .child(
                                IconView::new(IconRole::ChevronDown)
                                    .size(CHEVRON_SIZE)
                                    .color(secondary),
                            ),
                    ),
            )
    }
}

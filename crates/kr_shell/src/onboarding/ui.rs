//! What every step of setup draws with, and the buttons they share.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Pixels, Role, SharedString, SubtreeTransform, Window, div,
    transformed, transparent_black,
};
use kr_core::model::ui_text::onboarding::OnboardingText;
use kr_i18n::{Argument as _, FluentArgs};
use kr_ui::{
    ActiveTheme as _, FocusRing, keyboard_focused,
    tokens::settings::{ONBOARDING, SETTINGS},
};

use crate::{
    ShellSession,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
};

use super::{
    OnboardingView,
    controls::{Control, Controls, Drawn, probe},
    motion::Clock,
    style::{OnboardingStyle, rem},
};

pub(super) struct Ui<'a, 'b> {
    pub controls: &'a mut Controls,
    pub style: &'a OnboardingStyle,
    pub session: &'a ShellSession,
    pub clock: Clock,
    pub right_to_left: bool,
    pub window: &'a Window,
    pub cx: &'a Context<'b, OnboardingView>,
}

/// A text button of a card.
pub(super) struct ButtonSpec {
    pub control: Control,
    pub label: SharedString,
    pub primary: bool,
    pub enabled: bool,
}

impl Ui<'_, '_> {
    /// A row in reading order.
    pub(super) fn row(&self) -> Div {
        div()
            .flex()
            .when(self.right_to_left, Styled::flex_row_reverse)
    }

    /// Aligns text to the reading direction.
    pub(super) fn aligned(&self, text: Div) -> Div {
        text.when(self.right_to_left, Styled::text_right)
    }

    pub(super) fn draw(&mut self, control: Control) -> Drawn {
        self.controls.draw(control, self.clock.now, self.cx)
    }

    /// Whether to draw the focus rectangle on a control.
    pub(super) fn ringed(&self, drawn: &Drawn) -> bool {
        keyboard_focused(&drawn.focus, self.window)
    }

    pub(super) fn button(&mut self, spec: ButtonSpec) -> AnyElement {
        self.sized_button(spec, ONBOARDING.button_rem, true)
    }

    /// The header's Back, which has no padding of its own.
    pub(super) fn plain_button(&mut self, spec: ButtonSpec, size: f32) -> AnyElement {
        self.sized_button(spec, size, false)
    }

    fn sized_button(&mut self, spec: ButtonSpec, size: f32, padded: bool) -> AnyElement {
        let ButtonSpec {
            control,
            label,
            primary,
            enabled,
        } = spec;
        let drawn = self.draw(control);
        let ring = enabled && self.ringed(&drawn);
        let radius = self
            .cx
            .theme()
            .corner(|corners| corners.button, ONBOARDING.button_radius);
        let ink = if primary {
            self.style.on_accent
        } else {
            self.style.accent
        };
        let button = div()
            .id(control.id())
            .role(Role::Button)
            .aria_label(label.clone())
            .track_focus(&drawn.focus.tab_stop(enabled))
            .relative()
            .occlude()
            .rounded(radius)
            .when(padded, |button| {
                button
                    .px(rem(ONBOARDING.button_padding_inline_rem))
                    .py(rem(ONBOARDING.button_padding_block_rem) / 2.0)
            })
            .when(primary, |button| button.bg(self.style.accent))
            .on_hover(self.hover(control))
            .when(enabled, |button| {
                button.on_click(self.cx.listener(move |view, _, _, cx| {
                    view.activate(control, cx);
                }))
            })
            .child(self.style.label(size, ink, label).text_center())
            .child(probe(drawn.bounds))
            .when(ring, |button| button.child(FocusRing::new(radius)));
        grown(button, drawn.hover, ONBOARDING.button_scale)
    }

    /// A bordered button in Settings' style.
    pub(super) fn outlined_button(&mut self, spec: ButtonSpec, radius: Pixels) -> AnyElement {
        let ButtonSpec {
            control,
            label,
            enabled,
            ..
        } = spec;
        let drawn = self.draw(control);
        let ring = enabled && self.ringed(&drawn);
        let theme = self.cx.theme();
        let paint = theme.button_paint(transparent_black().into(), self.style.border);
        let ink = theme
            .look_colors()
            .map_or(self.style.accent, |_| self.style.text);
        div()
            .id(control.id())
            .role(Role::Button)
            .aria_label(label.clone())
            .track_focus(&drawn.focus.tab_stop(enabled))
            .relative()
            .occlude()
            .flex_none()
            .flex()
            .items_center()
            .min_h(theme.sizes.settings.button_min_height)
            .px(theme.sizes.settings.button_padding_inline)
            .py(SETTINGS.button_padding_block)
            .rounded(radius)
            .border(SETTINGS.border_width)
            .border_color(paint.border)
            .bg(paint.rest)
            .text_size(theme.settings_font(SETTINGS.description_size))
            .text_color(ink)
            .map(|button| {
                if enabled {
                    button
                        .hover(move |style| paint.hovered(style))
                        .on_click(self.cx.listener(move |view, _, _, cx| {
                            view.activate(control, cx);
                        }))
                } else {
                    button.opacity(0.45)
                }
            })
            .child(label)
            .child(probe(drawn.bounds))
            .when(ring, |button| button.child(FocusRing::new(radius)))
            .into_any_element()
    }

    /// Grows a control while the pointer is over it.
    pub(super) fn hover(
        &self,
        control: Control,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        self.cx.listener(move |view, hovered: &bool, _, cx| {
            view.hover(control, *hovered, cx);
        })
    }

    /// Shows a control's name while the pointer rests on it.
    pub(super) fn tooltip(
        &self,
        control: Control,
        label: SharedString,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let host = Rc::clone(self.session.host());
        move |hovered, window, cx| {
            if *hovered {
                tooltip_hover(control.id(), label.clone(), Rc::clone(&host), window, cx);
            } else {
                tooltip_leave(&control.id(), cx);
            }
        }
    }
}

/// Draws a control grown around its centre, keeping its hit box.
pub(super) fn grown(control: impl IntoElement, hover: f32, scale: f32) -> AnyElement {
    if hover <= 0.0 {
        return control.into_any_element();
    }
    transformed(
        control,
        SubtreeTransform {
            scale: (scale - 1.0).mul_add(hover, 1.0),
            ..SubtreeTransform::default()
        },
    )
    .paint_only()
    .into_any_element()
}

/// Setup's text in the interface language.
pub(super) fn words(text: OnboardingText<'_>) -> SharedString {
    let mut arguments = FluentArgs::new();
    if let OnboardingText::OnboardingStepOf { step, total } = text {
        arguments.set("step", step.into_fluent());
        arguments.set("total", total.into_fluent());
    } else if let OnboardingText::OnboardingImporting { source }
    | OnboardingText::OnboardingImported { source }
    | OnboardingText::OnboardingImportFailed { source } = text
    {
        arguments.set("source", source.into_fluent());
    }
    kr_i18n::text_with(text.fluent_id(), &arguments)
}

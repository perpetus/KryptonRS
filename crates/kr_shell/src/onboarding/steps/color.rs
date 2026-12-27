//! Choosing the window's colour. The page behind the card is the field.

use gpui::prelude::*;
use gpui::{AnyElement, Role, SharedString, div, px};
use kr_core::{
    metrics::theme_editor as metrics,
    model::workspace_theme::{MAX_THEME_POINTS, ThemeScheme},
    presentation::onboarding::Onboarding,
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, FocusRing, IconRole, IconView, tokens::theme_editor as tokens};

use crate::{
    chrome::{
        backdrop::core_color_to_rgba,
        editor_palette::{disabled_button_fill, editor_colors},
    },
    onboarding::{
        controls::{Control, probe},
        style::GAP,
        ui::Ui,
    },
};

/// The colour schemes in button order.
pub(in crate::onboarding) const SCHEMES: [ThemeScheme; 3] =
    [ThemeScheme::System, ThemeScheme::Light, ThemeScheme::Dark];

struct Tool {
    control: Control,
    icon: IconRole,
    label: SharedString,
    enabled: bool,
    selected: bool,
}

pub(super) fn controls(ui: &mut Ui<'_, '_>, vm: &Onboarding<'_>) -> AnyElement {
    let theme = vm.color.theme;
    let points = theme.map_or(0, |theme| theme.point_count);
    let scheme = theme.map(|theme| theme.scheme);
    let icons = [
        (IconRole::Sparkles, t!("theme-system")),
        (IconRole::Sun, t!("theme-light")),
        (IconRole::WeatherMoon, t!("theme-dark")),
    ];
    let schemes: Vec<_> = SCHEMES
        .into_iter()
        .zip(icons)
        .enumerate()
        .map(|(index, (choice, (icon, label)))| {
            tool(
                ui,
                Tool {
                    control: Control::Scheme(index),
                    icon,
                    label,
                    enabled: true,
                    selected: scheme == Some(choice),
                },
            )
        })
        .collect();
    let swatches: Vec<_> = vm
        .color
        .presets
        .iter()
        .enumerate()
        .map(|(index, preset)| {
            swatch(
                ui,
                Control::Preset(vm.color.first_preset + index),
                core_color_to_rgba(preset.color),
            )
        })
        .collect();
    let tools = [
        Tool {
            control: Control::AddPoint,
            icon: IconRole::Add,
            label: t!("theme-add"),
            enabled: points > 0 && points < MAX_THEME_POINTS,
            selected: false,
        },
        Tool {
            control: Control::RemovePoint,
            icon: IconRole::Remove,
            label: t!("theme-remove"),
            enabled: points > 0,
            selected: false,
        },
        Tool {
            control: Control::Harmony,
            icon: IconRole::Options,
            label: t!("theme-harmony"),
            enabled: points > 1,
            selected: false,
        },
    ]
    .map(|spec| tool(ui, spec));
    div()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(ui.row().gap(tokens::BUTTON_GAP).children(schemes))
        .child(
            ui.row()
                .flex_wrap()
                .gap(tokens::BUTTON_GAP)
                .children(swatches),
        )
        .child(ui.row().gap(tokens::BUTTON_GAP).children(tools))
        .into_any_element()
}

fn tool(ui: &mut Ui<'_, '_>, spec: Tool) -> AnyElement {
    let Tool {
        control,
        icon,
        label,
        enabled,
        selected,
    } = spec;
    let drawn = ui.draw(control);
    let ring = enabled && ui.ringed(&drawn);
    let theme = ui.cx.theme();
    let colors = editor_colors(theme);
    let radius = theme.corner(|corners| corners.button, tokens::BUTTON_RADIUS);
    div()
        .id(control.id())
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&drawn.focus.tab_stop(enabled))
        .relative()
        .occlude()
        .flex_none()
        .size(tokens::BUTTON_SIZE)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .when(selected, |button| button.bg(colors.selection))
        .when(!enabled, |button| {
            button.bg(disabled_button_fill(theme.appearance))
        })
        .on_hover(ui.tooltip(control, label))
        .when(enabled, |button| {
            button
                .hover(move |button| button.bg(colors.hover))
                .active(move |button| button.bg(colors.selection))
                .on_click(ui.cx.listener(move |view, _, _, cx| {
                    view.activate(control, cx);
                }))
        })
        .child(
            IconView::new(icon)
                .size(tokens::ICON_SIZE)
                .color(colors.foreground)
                .enabled(enabled),
        )
        .child(probe(drawn.bounds))
        .when(ring, |button| button.child(FocusRing::new(radius)))
        .into_any_element()
}

fn swatch(ui: &mut Ui<'_, '_>, control: Control, color: gpui::Rgba) -> AnyElement {
    let drawn = ui.draw(control);
    let ring = ui.ringed(&drawn);
    let side = px(metrics::SWATCH_SIZE);
    let radius = ui.cx.theme().resolve_radius(side / 2.0);
    let label = t!("theme-preset");
    div()
        .id(control.id())
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&drawn.focus)
        .relative()
        .occlude()
        .flex_none()
        .size(side)
        .rounded(radius)
        .bg(color)
        .on_hover(ui.tooltip(control, label))
        .on_click(ui.cx.listener(move |view, _, _, cx| {
            view.activate(control, cx);
        }))
        .child(probe(drawn.bounds))
        .when(ring, |swatch| swatch.child(FocusRing::new(radius)))
        .into_any_element()
}

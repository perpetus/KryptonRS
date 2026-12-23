//! Choosing the window's layout.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, div, px};
use kr_core::{
    model::layout::LayoutPrefs,
    presentation::{onboarding::Onboarding, settings::layout::SETTINGS_LAYOUTS},
};
use kr_i18n::t;
use kr_ui::{LayoutPreview, ToggleSwitch, tokens::settings::SETTINGS_LAYOUT_PREVIEW};

use crate::{
    onboarding::{
        choice::ChoiceSpec,
        controls::Control,
        style::{GAP, HALF_GAP},
        ui::Ui,
    },
    settings::appearance_options::build_layout_preview_spec,
};

const COLUMNS: u16 = 3;
/// A card's borders, radio mark and the gap after it.
const CARD_CHROME: f32 = 2.0 + 20.0;
/// WinUI's `ToggleSwitch` header and content gaps.
const HEADER_GAP: f32 = 4.0;
const STATE_GAP: f32 = 10.0;

pub(super) fn controls(
    ui: &mut Ui<'_, '_>,
    vm: &Onboarding<'_>,
    prefs: &LayoutPrefs,
) -> AnyElement {
    let columns = f32::from(COLUMNS);
    let (inner, half) = (f32::from(ui.inner), f32::from(HALF_GAP));
    let card = half.mul_add(-(columns - 1.0), inner) / columns;
    let width = half
        .mul_add(-3.0, card - CARD_CHROME)
        .clamp(1.0, f32::from(SETTINGS_LAYOUT_PREVIEW.diagram_width));
    let height = (width * SETTINGS_LAYOUT_PREVIEW.height / SETTINGS_LAYOUT_PREVIEW.width)
        .min(f32::from(SETTINGS_LAYOUT_PREVIEW.onboarding_max_height));
    let group: Rc<[Control]> = super::layouts().map(Control::Layout).collect();
    let (surface, ink) = (ui.style.card, ui.style.text);
    let cards: Vec<_> = SETTINGS_LAYOUTS
        .iter()
        .map(|item| {
            let diagram = LayoutPreview::new(build_layout_preview_spec(prefs, item.choice))
                .size(px(width), px(height))
                .colors(surface, ink);
            ui.choice(ChoiceSpec {
                control: Control::Layout(item.choice),
                group: Rc::clone(&group),
                chosen: Some(Control::Layout(vm.shape.layout)),
                label: kr_i18n::text(item.label.fluent_id()),
                detail: None,
                icon: None,
                illustration: Some(
                    div()
                        .flex()
                        .justify_center()
                        .child(diagram)
                        .into_any_element(),
                ),
                compact: true,
                enabled: true,
            })
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(
            div()
                .grid()
                .grid_cols(COLUMNS)
                .gap(HALF_GAP)
                .children(cards),
        )
        .when(vm.shape.side_available, |step| {
            step.child(side(ui, vm.shape.sidebar_right))
        })
        .into_any_element()
}

/// The switch that puts the sidebar on the right.
fn side(ui: &mut Ui<'_, '_>, right: bool) -> AnyElement {
    let drawn = ui.draw(Control::Side);
    let style = ui.style;
    let label = t!("settings-sidebar-right");
    let toggle = ToggleSwitch::new(Control::Side.id(), label.clone(), right)
        .fill_on(style.accent)
        .thumb_on(style.on_accent)
        .border_off(style.radio)
        .thumb_off(style.radio)
        .focus_handle(drawn.focus)
        .on_toggle({
            let view = ui.cx.weak_entity();
            move |_, _, cx| {
                drop(view.update(cx, |view, cx| view.activate(Control::Side, cx)));
            }
        });
    let state = if right {
        t!("onboarding-switch-on")
    } else {
        t!("onboarding-switch-off")
    };
    div()
        .flex()
        .flex_col()
        .gap(px(HEADER_GAP))
        .child(ui.aligned(style.words(1.0, style.text, label)))
        .child(
            ui.row()
                .items_center()
                .gap(px(STATE_GAP))
                .child(toggle)
                .child(style.words(1.0, style.text, state)),
        )
        .into_any_element()
}

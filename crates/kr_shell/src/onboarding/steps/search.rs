//! Choosing the default search engine.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div};
use kr_core::presentation::onboarding::Onboarding;

use crate::onboarding::{choice::ChoiceSpec, controls::Control, style::HALF_GAP, ui::Ui};

pub(super) fn controls(ui: &mut Ui<'_, '_>, vm: &Onboarding<'_>) -> AnyElement {
    let group: Rc<[Control]> = vm
        .flow
        .services
        .engines()
        .iter()
        .map(|engine| Control::Engine(engine.id))
        .collect();
    let choices: Vec<AnyElement> = vm
        .search_engines()
        .map(|(engine, image)| {
            let icon = ui.tile(image);
            ui.choice(ChoiceSpec {
                control: Control::Engine(engine.id),
                group: Rc::clone(&group),
                chosen: vm.engine.map(Control::Engine),
                label: SharedString::from(engine.name.clone()),
                detail: Some(SharedString::from(engine.keyword.clone())),
                icon: Some(icon),
                illustration: None,
                compact: false,
                enabled: true,
            })
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(HALF_GAP)
        .children(choices)
        .into_any_element()
}

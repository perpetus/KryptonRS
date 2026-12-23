//! Copying from another profile on this PC.

use std::{iter, rc::Rc};

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div};
use kr_core::{
    model::{
        onboarding::{ImportData, ImportPhase},
        ui_text::onboarding::OnboardingText,
    },
    presentation::onboarding::{Onboarding, steps::import_data_text},
};

use crate::onboarding::{
    choice::ChoiceSpec,
    controls::Control,
    style::{GAP, HALF_GAP},
    ui::{Ui, words},
};

const ITEMS: [ImportData; 6] = [
    ImportData::Bookmarks,
    ImportData::History,
    ImportData::Passwords,
    ImportData::SearchEngines,
    ImportData::Autofill,
    ImportData::Extensions,
];

pub(super) fn controls(ui: &mut Ui<'_, '_>, vm: &Onboarding<'_>) -> AnyElement {
    let state = vm.flow.state;
    let busy = state.import_requested
        || matches!(
            state.import.phase,
            ImportPhase::Running | ImportPhase::Succeeded
        );
    let chosen = state.draft.import_source;
    let group: Rc<[Control]> = state
        .import_sources()
        .iter()
        .map(|source| Control::Source(Some(source.id)))
        .chain(iter::once(Control::Source(None)))
        .collect();
    let mut choices: Vec<AnyElement> = vm
        .import_sources()
        .map(|(source, image)| {
            let icon = ui.tile(image);
            ui.choice(ChoiceSpec {
                control: Control::Source(Some(source.id)),
                group: Rc::clone(&group),
                chosen: Some(Control::Source(chosen)),
                label: SharedString::from(source.name.clone()),
                detail: None,
                icon: Some(icon),
                illustration: None,
                compact: false,
                enabled: !busy,
            })
        })
        .collect();
    choices.push(ui.choice(ChoiceSpec {
        control: Control::Source(None),
        group,
        chosen: Some(Control::Source(chosen)),
        label: words(OnboardingText::OnboardingImportNone),
        detail: None,
        icon: None,
        illustration: None,
        compact: false,
        enabled: !busy,
    }));
    let offered = chosen.and_then(|id| state.find_import_source(id));
    let items: Option<Vec<AnyElement>> = offered.map(|source| {
        ITEMS
            .into_iter()
            .filter(|item| source.items.has(*item))
            .map(|item| {
                ui.check(
                    Control::Item(item),
                    words(import_data_text(item)),
                    state.draft.import_items.has(item),
                    !busy,
                )
            })
            .collect()
    });
    div()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(div().flex().flex_col().gap(HALF_GAP).children(choices))
        .children(items.map(|items| {
            div()
                .flex()
                .flex_col()
                .when_else(ui.right_to_left, Styled::items_end, Styled::items_start)
                .children(items)
        }))
        .into_any_element()
}

//! The controls of each setup step.

mod color;
mod import;
mod privacy;
mod ready;
mod search;
mod shape;

use gpui::AnyElement;
use kr_core::{
    model::{layout::LayoutPrefs, onboarding::OnboardingStep, settings::LayoutChoice},
    presentation::{onboarding::Onboarding, settings::layout::SETTINGS_LAYOUTS},
};

use super::{controls::Control, ui::Ui};

pub(super) use color::SCHEMES;
pub(super) use privacy::confirmation;
pub(super) use ready::can_request_default;

/// The controls under a step's words.
pub(super) fn controls(
    ui: &mut Ui<'_, '_>,
    step: OnboardingStep,
    vm: &Onboarding<'_>,
    prefs: &LayoutPrefs,
    expanded: &super::Expanded,
) -> Option<AnyElement> {
    match step {
        OnboardingStep::Ignition => None,
        OnboardingStep::Shape => Some(shape::controls(ui, vm, prefs)),
        OnboardingStep::Color => Some(color::controls(ui, vm)),
        OnboardingStep::Import => Some(import::controls(ui, vm)),
        OnboardingStep::Search => Some(search::controls(ui, vm)),
        OnboardingStep::Privacy => Some(privacy::controls(ui, vm, expanded)),
        OnboardingStep::DefaultBrowser => ready::default_status(ui, vm),
        OnboardingStep::Ready => Some(ready::summary(ui, vm)),
    }
}

/// Every layout in reading order.
pub(super) fn layouts() -> impl Iterator<Item = LayoutChoice> {
    SETTINGS_LAYOUTS.iter().map(|item| item.choice)
}

/// The control that takes focus when a step opens.
pub(super) fn first_control(step: OnboardingStep, vm: &Onboarding<'_>) -> Control {
    match step {
        OnboardingStep::Ignition => Control::Begin,
        OnboardingStep::Shape => Control::Layout(vm.shape.layout),
        OnboardingStep::Color => Control::Scheme(0),
        OnboardingStep::Import => {
            let state = vm.flow.state;
            Control::Source(
                state
                    .draft
                    .import_source
                    .or_else(|| state.import_sources().first().map(|source| source.id)),
            )
        }
        OnboardingStep::Search => vm
            .engine
            .or_else(|| vm.flow.services.engines().first().map(|engine| engine.id))
            .map_or(Control::Primary, Control::Engine),
        OnboardingStep::Privacy | OnboardingStep::DefaultBrowser | OnboardingStep::Ready => {
            Control::Primary
        }
    }
}

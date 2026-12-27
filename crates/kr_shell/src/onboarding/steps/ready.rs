//! The default browser step's status and the closing summary.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, SharedString, div};
use kr_core::{
    model::{browser_services::DefaultBrowserFlag, ui_text::onboarding::OnboardingText},
    presentation::{
        onboarding::{Onboarding, steps::OnboardingFlow},
        settings::layout::SETTINGS_LAYOUTS,
    },
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, IconRole, IconView, tokens::settings::ONBOARDING};

use crate::onboarding::{
    controls::Control,
    style::{GAP, HALF_GAP, rem},
    ui::{ButtonSpec, Ui, words},
};

/// Whether Windows can still be asked to make Krypton the default.
pub(in crate::onboarding) fn can_request_default(flow: OnboardingFlow<'_>) -> bool {
    let flags = flow.services.default_browser;
    flags.has(DefaultBrowserFlag::CanSet)
        && !flags.has(DefaultBrowserFlag::IsDefault)
        && !flags.has(DefaultBrowserFlag::Managed)
        && !flow.state.default_requested
}

fn line(ui: &Ui<'_, '_>, checked: bool, text: SharedString, bold: bool) -> AnyElement {
    let label = ui
        .style
        .words(ONBOARDING.body_rem, ui.style.text, text)
        .when(bold, |label| label.font_weight(FontWeight::BOLD));
    ui.row()
        .items_center()
        .gap(HALF_GAP)
        .when(checked, |line| {
            line.child(
                IconView::new(IconRole::Check)
                    .size(rem(ONBOARDING.body_rem))
                    .color(ui.style.accent),
            )
        })
        .child(ui.aligned(label).flex_1().min_w_0())
        .into_any_element()
}

/// What Windows answered, or that it hasn't yet.
pub(super) fn default_status(ui: &Ui<'_, '_>, vm: &Onboarding<'_>) -> Option<AnyElement> {
    let flags = vm.flow.services.default_browser;
    if flags.has(DefaultBrowserFlag::IsDefault) {
        let text = words(OnboardingText::OnboardingDefaultDone);
        return Some(line(ui, true, text, true));
    }
    (vm.flow.state.default_requested || flags.has(DefaultBrowserFlag::Pending)).then(|| {
        line(
            ui,
            false,
            words(OnboardingText::OnboardingDefaultWaiting),
            true,
        )
    })
}

/// What was chosen on the way here.
pub(super) fn summary(ui: &mut Ui<'_, '_>, vm: &Onboarding<'_>) -> AnyElement {
    let layout = SETTINGS_LAYOUTS
        .iter()
        .find(|item| item.choice == vm.shape.layout)
        .map(|item| kr_i18n::text(item.label.fluent_id()));
    let engine = vm.engine.and_then(|id| {
        vm.flow
            .services
            .engines()
            .iter()
            .find(|engine| engine.id == id)
            .map(|engine| SharedString::from(engine.name.clone()))
    });
    let default = vm
        .flow
        .services
        .default_browser
        .has(DefaultBrowserFlag::IsDefault)
        .then(|| words(OnboardingText::OnboardingDefaultDone));
    let lines = [layout, engine, vm.import_status.map(words), default]
        .map(|text| text.map(|text| line(ui, true, text, false)));
    let restart = (vm.privacy_restart && vm.flow.privacy.can_relaunch).then(|| relaunch(ui, true));
    div()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(HALF_GAP)
                .children(lines.into_iter().flatten()),
        )
        .children(restart.map(|button| ui.row().child(button)))
        .into_any_element()
}

/// Restarts the browser so the privacy choices apply.
pub(super) fn relaunch(ui: &mut Ui<'_, '_>, enabled: bool) -> AnyElement {
    let theme = ui.cx.theme();
    let radius = theme.corner(|corners| corners.button, theme.sizes.settings.card_radius);
    ui.outlined_button(
        ButtonSpec {
            control: Control::Relaunch,
            label: t!("privacy-relaunch"),
            primary: false,
            enabled,
        },
        radius,
    )
}

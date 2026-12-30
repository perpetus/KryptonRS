//! Turning on features that share data, with the cards Settings uses.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, SharedString, WeakEntity, div, px};
use kr_core::{
    core::ids::PrivacyFeatureId,
    model::privacy_features::{PrivacyFeature, PrivacyFeatureGroup},
    presentation::onboarding::Onboarding,
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, SettingsSectionView, color::argb, tokens::settings::SETTINGS};

use crate::{
    onboarding::{
        Expanded, OnboardingView,
        controls::{Control, probe},
        style::{GAP, HALF_GAP},
        ui::Ui,
    },
    settings::{
        privacy::{
            ConfirmationFocus, PrivacyCallbacks, group_label_key, render_confirmation_dialog,
            render_feature_card,
        },
        style::SettingsStyle,
    },
};

const GROUPS: [PrivacyFeatureGroup; 3] = [
    PrivacyFeatureGroup::Remote,
    PrivacyFeatureGroup::LocalNetwork,
    PrivacyFeatureGroup::OnDevice,
];
/// The notice's edge in a card, and WinUI's critical colour for its border.
const NOTICE_PADDING: f32 = 10.0;
const ERROR_BORDER: u32 = 0xFFCC_3333;

fn callbacks(view: &WeakEntity<OnboardingView>) -> PrivacyCallbacks {
    let expand = view.clone();
    let toggle = view.clone();
    let manage = view.clone();
    let relaunch = view.clone();
    PrivacyCallbacks {
        // Settings' links to browser pages are not part of setup.
        on_action: Rc::new(|_, _, _| {}),
        on_browser_setting: Rc::new(|_, _, _, _| {}),
        on_site_settings: Rc::new(|_, _| {}),
        on_toggle_expand: Rc::new(move |id, _, cx| {
            drop(expand.update(cx, |view, cx| view.expand(id, cx)));
        }),
        on_toggle_feature: Rc::new(move |id, enabled, _, cx| {
            drop(toggle.update(cx, |view, cx| {
                view.answer(cx, move |session, cx| {
                    session.request_privacy_feature(id, enabled, cx);
                });
            }));
        }),
        on_manage: Rc::new(move |id, _, cx| {
            drop(manage.update(cx, |view, cx| {
                view.answer(cx, move |session, cx| {
                    session.manage_privacy_feature(id, cx);
                });
            }));
        }),
        on_relaunch: Rc::new(move |_, cx| {
            drop(relaunch.update(cx, |view, cx| view.activate(Control::Relaunch, cx)));
        }),
    }
}

pub(super) fn controls(
    ui: &mut Ui<'_, '_>,
    vm: &Onboarding<'_>,
    expanded: &Expanded,
) -> AnyElement {
    let block = ui.draw(Control::Privacy);
    let style = SettingsStyle::resolve(ui.cx);
    let callbacks = callbacks(&ui.cx.weak_entity());
    let restart = vm.privacy_restart.then(|| {
        let button = super::ready::relaunch(ui, vm.flow.privacy.can_relaunch);
        notice(ui, &style, false, t!("privacy-restart")).child(button)
    });
    let failed = vm
        .flow
        .privacy
        .failed
        .then(|| notice(ui, &style, true, t!("privacy-error")));
    let groups: Vec<AnyElement> = GROUPS
        .into_iter()
        .filter_map(|group| {
            let cards: Vec<AnyElement> = vm
                .privacy_rows()
                .filter(|row| row.value.group == group)
                .map(|row| {
                    render_feature_card(
                        row.value,
                        row.editable,
                        expanded.contains(&row.value.id),
                        style,
                        &callbacks,
                        ui.cx,
                    )
                })
                .collect();
            (!cards.is_empty()).then(|| {
                SettingsSectionView::new(kr_i18n::text(group_label_key(group)), style.foreground)
                    .children(cards)
                    .into_any_element()
            })
        })
        .collect();
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(probe(block.bounds))
        .child(
            ui.aligned(
                ui.style
                    .words(1.0, ui.style.text, t!("privacy-optional-features"))
                    .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .children(failed)
        .children(restart)
        .children(groups)
        .into_any_element()
}

/// A line about the whole list, above it.
fn notice(ui: &Ui<'_, '_>, style: &SettingsStyle, error: bool, text: SharedString) -> gpui::Div {
    let theme = ui.cx.theme();
    ui.row()
        .items_center()
        .justify_between()
        .gap(HALF_GAP)
        .px(theme.sizes.settings.row_inset)
        .py(px(NOTICE_PADDING))
        .rounded(style.card_radius)
        .border(SETTINGS.border_width)
        .border_color(if error && !style.high_contrast {
            argb(ERROR_BORDER)
        } else {
            style.border
        })
        .bg(style.surface)
        .child(
            ui.aligned(div())
                .flex_1()
                .min_w_0()
                .text_size(theme.settings_font(SETTINGS.description_size))
                .text_color(style.foreground)
                .child(text),
        )
}

/// Asks before a feature with a real privacy cost turns on.
pub(in crate::onboarding) fn confirmation(
    feature: &PrivacyFeature,
    focus: &ConfirmationFocus,
    view: &WeakEntity<OnboardingView>,
    cx: &App,
) -> AnyElement {
    let view = view.clone();
    render_confirmation_dialog(
        feature,
        SettingsStyle::resolve(cx),
        Rc::new(move |id: PrivacyFeatureId, accepted, _, cx| {
            drop(view.update(cx, |view, cx| view.confirm(id, accepted, cx)));
        }),
        Some(focus),
        cx,
    )
}

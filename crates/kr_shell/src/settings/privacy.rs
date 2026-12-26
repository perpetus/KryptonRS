//! Settings Privacy page: browser privacy action links and optional privacy
//! features grouped by where data is processed (`settings_privacy.cpp:1-300`).

use std::{collections::HashSet, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, FocusHandle, FontWeight, Role, SharedString, Window, div, px,
};
use kr_core::{
    core::ids::PrivacyFeatureId,
    model::{
        browser_settings::SettingsAction,
        privacy_features::{PrivacyFeature, PrivacyFeatureGroup, PrivacyRisk},
        ui_text::settings::SettingsText,
    },
    presentation::{
        privacy_features::{PrivacyFeatureRows, PrivacyFeatures},
        settings::{pages::SettingsPanel, text::SettingsLabel},
    },
    state::privacy_features::PrivacyFeaturesState,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconView, SettingsCard, SettingsRow, SettingsSectionView,
    ToggleSwitch, tokens::settings::SETTINGS,
};

use super::{browser_rows, general::SettingsActionHandler, style::SettingsStyle};

pub(crate) type PrivacyExpandHandler = Rc<dyn Fn(PrivacyFeatureId, &mut Window, &mut App)>;
pub(crate) type PrivacyToggleHandler = Rc<dyn Fn(PrivacyFeatureId, bool, &mut Window, &mut App)>;
pub(crate) type PrivacyConfirmHandler = Rc<dyn Fn(PrivacyFeatureId, bool, &mut Window, &mut App)>;
pub(crate) type PrivacyManageHandler = Rc<dyn Fn(PrivacyFeatureId, &mut Window, &mut App)>;
pub(crate) type PrivacyRelaunchHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type SiteSettingsHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Callbacks for the Privacy Settings page.
#[derive(Clone)]
pub(crate) struct PrivacyCallbacks {
    pub on_action: SettingsActionHandler,
    pub on_site_settings: SiteSettingsHandler,
    pub on_toggle_expand: PrivacyExpandHandler,
    pub on_toggle_feature: PrivacyToggleHandler,
    pub on_manage: PrivacyManageHandler,
    pub on_relaunch: PrivacyRelaunchHandler,
}

/// The consent dialog's buttons, for a host that keeps focus inside it.
pub(crate) struct ConfirmationFocus {
    pub cancel: FocusHandle,
    pub enable: FocusHandle,
}

pub(crate) const fn group_label_key(group: PrivacyFeatureGroup) -> &'static str {
    match group {
        PrivacyFeatureGroup::Remote => "privacy-remote",
        PrivacyFeatureGroup::LocalNetwork => "privacy-local-network",
        PrivacyFeatureGroup::OnDevice => "privacy-on-device",
    }
}

const fn risk_label_key(risk: PrivacyRisk) -> &'static str {
    match risk {
        PrivacyRisk::None => "privacy-risk-none",
        PrivacyRisk::Low => "privacy-risk-low",
        PrivacyRisk::Moderate => "privacy-risk-moderate",
        PrivacyRisk::High => "privacy-risk-high",
    }
}

pub(crate) fn render_feature_card(
    feature: &PrivacyFeature,
    editable: bool,
    expanded: bool,
    style: SettingsStyle,
    cb: &PrivacyCallbacks,
    cx: &App,
) -> AnyElement {
    let id = feature.id;
    let enabled = feature
        .flags
        .has(kr_core::model::privacy_features::PrivacyFeatureFlag::Enabled);
    let managed = feature
        .flags
        .has(kr_core::model::privacy_features::PrivacyFeatureFlag::Managed);
    let title = SharedString::from(feature.title.clone());
    let summary = SharedString::from(feature.summary.clone());
    let risk = kr_i18n::text(risk_label_key(feature.risk));
    let status_desc = if managed {
        format!("{summary} · {risk} · {}", kr_i18n::t!("settings-managed"))
    } else {
        format!("{summary} · {risk}")
    };

    let on_toggle = Rc::clone(&cb.on_toggle_feature);
    let toggle = ToggleSwitch::new(("privacy-feature-toggle", id.get()), title.clone(), enabled)
        .enabled(editable)
        .tab_stop()
        .fill_on(style.accent)
        .thumb_on(style.accent_ink)
        .border_off(style.secondary)
        .thumb_off(style.secondary)
        .on_toggle(move |requested, window, cx| {
            on_toggle(id, requested, window, cx);
        });

    let main_row = SettingsRow::new(title, style.foreground, style.secondary)
        .description(SharedString::from(status_desc))
        .control(toggle);

    let chevron = if expanded {
        IconRole::ChevronDown
    } else {
        IconRole::ChevronRight
    };
    let on_expand = Rc::clone(&cb.on_toggle_expand);
    let hover_bg = cx.theme().palette.button_hover;
    let expander_btn = div()
        .id(("privacy-feature-details", id.get()))
        .role(Role::Button)
        .aria_label(kr_i18n::t!("privacy-details"))
        .tab_index(0)
        .focus_visible(move |s| s.bg(hover_bg))
        .w_full()
        .min_h(SETTINGS.button_min_height)
        .px(SETTINGS.row_inset)
        .py(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .flex()
        .items_center()
        .justify_between()
        .text_size(cx.theme().scale_font(SETTINGS.description_size))
        .text_color(style.secondary)
        .on_click(move |_: &ClickEvent, window, cx| {
            on_expand(id, window, cx);
        })
        .child(kr_i18n::t!("privacy-details"))
        .child(
            IconView::new(Icon::Role(chevron))
                .size(px(12.0))
                .color(style.secondary),
        );

    let mut card = SettingsCard::new(style.surface, style.border)
        .row(main_row)
        .row(expander_btn);

    if expanded {
        let detail_block = |heading_key: &'static str, body: &str| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(cx.theme().scale_font(SETTINGS.description_size))
                        .text_color(style.foreground)
                        .child(kr_i18n::text(heading_key)),
                )
                .child(
                    div()
                        .text_size(cx.theme().scale_font(SETTINGS.description_size))
                        .text_color(style.secondary)
                        .child(SharedString::from(body.to_owned())),
                )
        };
        let mut details = div()
            .w_full()
            .px(SETTINGS.row_inset)
            .py(px(10.0))
            .flex()
            .flex_col()
            .gap(SETTINGS.row_gap)
            .child(detail_block("privacy-shared", &feature.data_shared))
            .child(detail_block("privacy-risk", &feature.risk_detail))
            .child(detail_block("privacy-off", &feature.when_off));
        if !feature.manage_url.is_empty() {
            let on_manage = Rc::clone(&cb.on_manage);
            details = details.child(
                div().pt(px(4.0)).child(
                    div()
                        .id(("privacy-feature-manage", id.get()))
                        .role(Role::Button)
                        .aria_label(kr_i18n::t!("privacy-manage"))
                        .tab_index(0)
                        .focus_visible(move |s| s.border_color(style.foreground))
                        .min_h(SETTINGS.button_min_height)
                        .px(SETTINGS.button_padding_inline)
                        .py(SETTINGS.button_padding_block)
                        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                        .border(SETTINGS.border_width)
                        .border_color(style.border)
                        .bg(style.surface)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(|s| s.opacity(0.86))
                        .text_size(cx.theme().scale_font(SETTINGS.description_size))
                        .text_color(style.foreground)
                        .flex()
                        .items_center()
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_manage(id, window, cx);
                        })
                        .child(kr_i18n::t!("privacy-manage")),
                ),
            );
        }
        card = card.row(details);
    }

    card.into_any_element()
}

/// Renders the Privacy Settings page using `PrivacyFeatureRows` ordering.
pub(crate) fn render_privacy(
    panel: &SettingsPanel<'_>,
    privacy: &PrivacyFeaturesState,
    rows_cache: &PrivacyFeatureRows,
    expanded: &HashSet<PrivacyFeatureId>,
    style: SettingsStyle,
    cb: &PrivacyCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;
    let vm: PrivacyFeatures<'_> = rows_cache.present(privacy);
    let hover_bg = cx.theme().palette.button_hover;

    // 1. Optional privacy features (when published by the host)
    if privacy.visible && !privacy.features().is_empty() {
        if privacy.failed {
            let border = if style.high_contrast {
                style.border
            } else {
                kr_ui::color::argb(0xFFCC_3333)
            };
            sections.push(
                div()
                    .w_full()
                    .px(SETTINGS.row_inset)
                    .py(px(10.0))
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                    .border(SETTINGS.border_width)
                    .border_color(border)
                    .bg(style.surface)
                    .text_size(cx.theme().scale_font(SETTINGS.description_size))
                    .text_color(style.foreground)
                    .child(kr_i18n::t!("privacy-error"))
                    .into_any_element(),
            );
        }
        if vm.restart_pending {
            let can_relaunch = privacy.can_relaunch;
            let on_relaunch = Rc::clone(&cb.on_relaunch);
            sections.push(
                div()
                    .w_full()
                    .px(SETTINGS.row_inset)
                    .py(px(10.0))
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                    .border(SETTINGS.border_width)
                    .border_color(style.border)
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(SETTINGS.control_gap)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(cx.theme().scale_font(SETTINGS.description_size))
                            .text_color(style.foreground)
                            .child(kr_i18n::t!("privacy-restart")),
                    )
                    .child(
                        div()
                            .id("privacy-relaunch-btn")
                            .role(Role::Button)
                            .aria_label(kr_i18n::t!("privacy-relaunch"))
                            .min_h(SETTINGS.button_min_height)
                            .px(SETTINGS.button_padding_inline)
                            .py(SETTINGS.button_padding_block)
                            .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                            .border(SETTINGS.border_width)
                            .border_color(style.border)
                            .bg(style.surface)
                            .flex()
                            .items_center()
                            .text_size(cx.theme().scale_font(SETTINGS.description_size))
                            .text_color(style.foreground)
                            .when(!can_relaunch, |el| el.opacity(0.45))
                            .when(can_relaunch, |el| {
                                el.cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .active(|s| s.opacity(0.86))
                                    .on_click(move |_: &ClickEvent, window, cx| {
                                        on_relaunch(window, cx);
                                    })
                            })
                            .child(kr_i18n::t!("privacy-relaunch")),
                    )
                    .into_any_element(),
            );
        }

        let mut feature_sections: Vec<AnyElement> = Vec::new();
        for group in [
            PrivacyFeatureGroup::Remote,
            PrivacyFeatureGroup::LocalNetwork,
            PrivacyFeatureGroup::OnDevice,
        ] {
            let group_rows: Vec<_> = vm.rows().filter(|row| row.value.group == group).collect();
            if group_rows.is_empty() {
                continue;
            }
            let mut group_view =
                SettingsSectionView::new(kr_i18n::text(group_label_key(group)), style.foreground);
            for row in group_rows {
                group_view = group_view.child(render_feature_card(
                    row.value,
                    row.editable,
                    expanded.contains(&row.value.id),
                    style,
                    cb,
                    cx,
                ));
            }
            feature_sections.push(group_view.into_any_element());
        }
        if !feature_sections.is_empty() {
            sections.push(
                SettingsSectionView::new(
                    kr_i18n::t!("privacy-optional-features"),
                    style.foreground,
                )
                .children(feature_sections)
                .into_any_element(),
            );
        }
    }

    // 2. Browser privacy action links
    let action_items = [
        (
            "settings-act-clear-data",
            SettingsAction::ClearData,
            SettingsText::SettingsClearData,
        ),
        (
            "settings-act-cookies",
            SettingsAction::Cookies,
            SettingsText::SettingsCookies,
        ),
        (
            "settings-act-security",
            SettingsAction::Security,
            SettingsText::SettingsSecurity,
        ),
        (
            "settings-act-privacy-services",
            SettingsAction::PrivacyServices,
            SettingsText::SettingsPrivacyServices,
        ),
    ];
    let mut action_rows: Vec<AnyElement> = Vec::new();
    for (id, action, text) in action_items {
        if !browser.supports_action(action) {
            continue;
        }
        let pending = browser.action.is_some_and(|a| a.value == action);
        let enabled = browser.actionable && browser.action.is_none();
        let on_action = Rc::clone(&cb.on_action);
        action_rows.push(browser_rows::action_row(
            id,
            SettingsLabel::Settings(text),
            Some(SettingsLabel::Settings(
                SettingsText::SettingsOpenBrowserHelp,
            )),
            action,
            enabled,
            pending,
            style,
            move |act, window, cx| on_action(act, window, cx),
            cx,
        ));
        if action == SettingsAction::Security && panel.state.capabilities.permissions_available {
            let on_site_settings = Rc::clone(&cb.on_site_settings);
            action_rows.push(browser_rows::page_row(
                "settings-act-site-settings",
                SettingsLabel::Settings(SettingsText::SettingsSitePermissions),
                Some(SettingsLabel::Settings(
                    SettingsText::SettingsOpenBrowserHelp,
                )),
                true,
                false,
                style,
                move |window, cx| on_site_settings(window, cx),
                cx,
            ));
        }
    }
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }

    sections
}

/// Renders the modal consent dialog when a moderate/high-risk privacy feature
/// awaits confirmation (`settings_privacy.cpp:261-298`).
pub(crate) fn render_confirmation_dialog(
    feature: &PrivacyFeature,
    style: SettingsStyle,
    on_confirm: PrivacyConfirmHandler,
    focus: Option<&ConfirmationFocus>,
    cx: &App,
) -> AnyElement {
    let id = feature.id;
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let on_accept = Rc::clone(&on_confirm);
    let on_cancel = on_confirm;
    let scrim = kr_ui::color::argb(0x8800_0000);

    div()
        .id("privacy-confirm-overlay")
        .absolute()
        .inset_0()
        .bg(scrim)
        .flex()
        .items_center()
        .justify_center()
        .p(SETTINGS.page_padding)
        .child(
            div()
                .id("privacy-confirm-dialog")
                .role(Role::Dialog)
                .w_full()
                .max_w(px(460.0))
                .p(px(20.0))
                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                .border(SETTINGS.border_width)
                .border_color(style.border)
                .bg(style.surface)
                .flex()
                .flex_col()
                .gap(SETTINGS.row_gap)
                .child(
                    div()
                        .text_size(theme.scale_font(SETTINGS.heading_size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(style.foreground)
                        .child(kr_i18n::t!("privacy-confirm")),
                )
                .child(
                    div()
                        .text_size(theme.scale_font(SETTINGS.body_size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(style.foreground)
                        .child(SharedString::from(feature.title.clone())),
                )
                .child(
                    div()
                        .text_size(theme.scale_font(SETTINGS.description_size))
                        .text_color(style.secondary)
                        .child(SharedString::from(feature.data_shared.clone())),
                )
                .child(
                    div()
                        .text_size(theme.scale_font(SETTINGS.description_size))
                        .text_color(style.secondary)
                        .child(SharedString::from(feature.risk_detail.clone())),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(SETTINGS.row_gap)
                        .child(
                            div()
                                .id("privacy-confirm-cancel")
                                .role(Role::Button)
                                .aria_label(kr_i18n::t!("privacy-cancel"))
                                .when_some(focus, |button, focus| {
                                    button
                                        .track_focus(&focus.cancel)
                                        .focus_visible(move |s| s.border_color(style.foreground))
                                })
                                .min_h(SETTINGS.button_min_height)
                                .px(SETTINGS.button_padding_inline)
                                .py(SETTINGS.button_padding_block)
                                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                                .border(SETTINGS.border_width)
                                .border_color(style.border)
                                .bg(style.surface)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .active(|s| s.opacity(0.86))
                                .flex()
                                .items_center()
                                .text_size(theme.scale_font(SETTINGS.description_size))
                                .text_color(style.foreground)
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    on_cancel(id, false, window, cx);
                                })
                                .child(kr_i18n::t!("privacy-cancel")),
                        )
                        .child(
                            div()
                                .id("privacy-confirm-enable")
                                .role(Role::Button)
                                .aria_label(kr_i18n::t!("privacy-enable"))
                                .border(SETTINGS.border_width)
                                .border_color(style.accent)
                                .when_some(focus, |button, focus| {
                                    button
                                        .track_focus(&focus.enable)
                                        .focus_visible(move |s| s.border_color(style.foreground))
                                })
                                .min_h(SETTINGS.button_min_height)
                                .px(SETTINGS.button_padding_inline)
                                .py(SETTINGS.button_padding_block)
                                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                                .bg(style.accent)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.92))
                                .active(|s| s.opacity(0.86))
                                .flex()
                                .items_center()
                                .text_size(theme.scale_font(SETTINGS.description_size))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(style.accent_ink)
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    on_accept(id, true, window, cx);
                                })
                                .child(kr_i18n::t!("privacy-enable")),
                        ),
                ),
        )
        .into_any_element()
}

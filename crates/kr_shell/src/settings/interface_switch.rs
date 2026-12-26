//! The legacy interface switch at the end of Appearance › Interface.
//!
//! The browser loads one interface module per process, so a change waits for
//! the next start. The browser offers the restart while one is pending.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, px};
use kr_core::{
    model::{
        browser_settings::{BrowserSetting, SettingsAction, SettingsControl},
        ui_text::settings::SettingsText,
    },
    presentation::settings::pages::SettingsPanel,
};
use kr_ui::SettingsRow;

use super::{
    appearance_options::{AppearanceCallbacks, toggle_row},
    browser_rows::{RowButton, row_button},
    style::SettingsStyle,
};

/// Renders the switch, and the restart row while a change is waiting.
pub(crate) fn interface_switch_rows(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let browser = panel.browser;
    let Some(snapshot) = browser
        .snapshot()
        .filter(|_| browser.supports_control(SettingsControl::LegacyInterface))
    else {
        return Vec::new();
    };
    let managed = browser.managed(SettingsControl::LegacyInterface);
    let pending = browser.pending(BrowserSetting::LegacyInterface);
    let description = if managed {
        "settings-managed"
    } else if pending {
        "settings-pending"
    } else {
        SettingsText::LegacyInterfaceHelp.fluent_id()
    };
    let on_change = Rc::clone(&cb.on_browser_setting);
    let mut rows = vec![toggle_row(
        "settings-legacy-interface",
        SettingsText::LegacyInterface.fluent_id(),
        Some(description),
        snapshot.legacy_interface,
        browser.editable && !managed && !pending,
        px(0.0),
        style,
        move |on, window, cx| {
            on_change(BrowserSetting::LegacyInterface, u32::from(on), window, cx);
        },
    )];

    if browser.supports_action(SettingsAction::Restart) {
        let title = kr_i18n::text(SettingsText::LegacyInterfaceRestart.fluent_id());
        let on_action = Rc::clone(&cb.on_action);
        let button = row_button(
            RowButton {
                id: "settings-legacy-interface-restart".into(),
                name: title.clone(),
                label: kr_i18n::t!("privacy-relaunch"),
                enabled: browser.actionable && browser.action.is_none(),
            },
            style,
            move |window, cx| on_action(SettingsAction::Restart, window, cx),
            cx,
        );
        rows.push(
            SettingsRow::new(title, style.foreground, style.secondary)
                .description(kr_i18n::text(
                    SettingsText::LegacyInterfaceRestartHelp.fluent_id(),
                ))
                .indented(true)
                .control(button)
                .into_any_element(),
        );
    }
    rows
}

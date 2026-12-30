//! The switches for Krypton's own services: all of them on Privacy and
//! security, and `!bang` shortcuts on Search.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, px};
use kr_core::{
    model::{
        browser_settings::{BrowserSetting, SettingsControl},
        ui_text::services::ServicesText,
    },
    presentation::settings::pages::SettingsPanel,
};
use kr_ui::{SettingsCard, SettingsSectionView};

use super::{appearance_options::toggle_row, general::BrowserSettingHandler, style::SettingsStyle};

/// The switch for every service, first on Privacy and security.
pub(crate) fn services_section(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    on_setting: &BrowserSettingHandler,
) -> Option<AnyElement> {
    let on = panel.browser.snapshot()?.krypton_services;
    section(
        &Switch {
            heading: kr_i18n::t!("services-heading"),
            id: "services-use",
            setting: BrowserSetting::KryptonServices,
            label: ServicesText::KryptonServices,
            help: ServicesText::KryptonServicesHelp.fluent_id(),
            on,
            available: true,
        },
        panel,
        style,
        on_setting,
    )
}

/// The `!bang` switch, below the default search engine.
pub(crate) fn bangs_section(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    on_setting: &BrowserSettingHandler,
) -> Option<AnyElement> {
    let snapshot = panel.browser.snapshot()?;
    let available = snapshot.krypton_services
        || !panel
            .browser
            .supports_control(SettingsControl::KryptonServices);
    section(
        &Switch {
            heading: kr_i18n::t!("services-bangs-heading"),
            id: "services-bangs",
            setting: BrowserSetting::Bangs,
            label: ServicesText::Bangs,
            help: if available {
                ServicesText::BangsHelp.fluent_id()
            } else {
                "services-off"
            },
            on: snapshot.bangs && available,
            available,
        },
        panel,
        style,
        on_setting,
    )
}

/// One switch and the text around it.
struct Switch {
    heading: SharedString,
    id: &'static str,
    setting: BrowserSetting,
    label: ServicesText,
    help: &'static str,
    on: bool,
    /// Whether what the switch depends on is turned on.
    available: bool,
}

fn section(
    switch: &Switch,
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    on_setting: &BrowserSettingHandler,
) -> Option<AnyElement> {
    let browser = panel.browser;
    let setting = switch.setting;
    if !browser.supports_control(setting.control()) {
        return None;
    }
    let managed = browser.managed(setting.control());
    let pending = browser.pending(setting);
    let description = if managed {
        "settings-managed"
    } else if pending {
        "settings-pending"
    } else {
        switch.help
    };
    let on_setting = Rc::clone(on_setting);
    let row = toggle_row(
        switch.id,
        switch.label.fluent_id(),
        Some(description),
        switch.on,
        browser.editable && switch.available && !managed && !pending,
        px(0.0),
        style,
        move |on, window, cx| on_setting(setting, u32::from(on), window, cx),
    );
    Some(
        SettingsSectionView::new(switch.heading.clone(), style.foreground)
            .child(SettingsCard::new(style.surface, style.border).rows(vec![row]))
            .into_any_element(),
    )
}

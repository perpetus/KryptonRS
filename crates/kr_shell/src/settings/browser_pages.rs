//! Browser-backed Settings pages: Search, Downloads, Languages, Accessibility,
//! and About (`settings_browser.cpp:750-938`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Role, SharedString, Window, div, px};
use kr_core::{
    core::ids::SearchEngineId,
    model::{
        browser_settings::{BrowserSetting, SettingsAction, SettingsControl},
        local_models::LocalModelsState,
        ui_text::settings::SettingsText,
    },
    presentation::settings::{pages::SettingsPanel, text::SettingsLabel},
};
use kr_ui::{
    ActiveTheme as _, ComboBox, ComboBoxItem, SettingsCard, SettingsRow, SettingsSectionView,
    tokens::settings::SETTINGS,
};

use super::{
    appearance_options::toggle_row,
    browser_rows,
    general::{BrowserSettingHandler, DropdownToggleHandler, SettingsActionHandler},
    local_models::{LocalModelCommandHandler, render_local_models},
    style::SettingsStyle,
};

pub(crate) type SearchEngineHandler = Rc<dyn Fn(SearchEngineId, &mut Window, &mut App)>;

/// Callbacks shared by the browser-backed Settings pages.
#[derive(Clone)]
pub(crate) struct BrowserPageCallbacks {
    pub open_dropdown: Option<SharedString>,
    pub on_toggle_dropdown: DropdownToggleHandler,
    pub on_browser_setting: BrowserSettingHandler,
    pub on_search_engine: SearchEngineHandler,
    pub on_action: SettingsActionHandler,
}

fn push_action_rows(
    out: &mut Vec<AnyElement>,
    items: &[(&'static str, SettingsAction, SettingsText)],
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    on_action: &SettingsActionHandler,
    cx: &App,
) {
    let browser = panel.browser;
    for &(id, action, text) in items {
        if !browser.supports_action(action) {
            continue;
        }
        let pending = browser.action.is_some_and(|a| a.value == action);
        let enabled = browser.actionable && browser.action.is_none();
        let cb = Rc::clone(on_action);
        out.push(browser_rows::action_row(
            id,
            SettingsLabel::Settings(text),
            Some(SettingsLabel::Settings(
                SettingsText::SettingsOpenBrowserHelp,
            )),
            action,
            enabled,
            pending,
            style,
            move |act, window, cx| cb(act, window, cx),
            cx,
        ));
    }
}

/// Renders the Search Settings page (`settings_browser.cpp:844-876`).
pub(crate) fn render_search(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &BrowserPageCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;
    let services = panel.services;
    let engines = services.engines();

    if browser.supports_control(SettingsControl::Search) && !engines.is_empty() {
        let managed = services.search_managed() || browser.managed(SettingsControl::Search);
        let pending = browser.pending_engine.is_some();
        let enabled = panel.state.capabilities.search_editable && !managed && !pending;
        let current = services
            .default_engine()
            .and_then(|id| engines.iter().position(|e| e.id == id));
        let items: Vec<ComboBoxItem> = engines
            .iter()
            .map(|e| ComboBoxItem::option(SharedString::from(e.name.clone())))
            .collect();
        let engine_ids: Vec<SearchEngineId> = engines.iter().map(|e| e.id).collect();
        let dropdown_id = SharedString::new_static("settings-search-engine");
        let open = cb.open_dropdown.as_ref() == Some(&dropdown_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_engine = Rc::clone(&cb.on_search_engine);
        let dd_id = dropdown_id.clone();

        let control = ComboBox::new(dropdown_id, kr_i18n::t!("settings-default-search"), items)
            .selected(current)
            .open(open)
            .enabled(enabled)
            .surface_color(style.surface)
            .border_color(style.border)
            .text_color(style.foreground)
            .secondary_color(style.secondary)
            .on_toggle_open(move |next, window, cx| {
                on_toggle(next.then(|| dd_id.clone()), window, cx);
            })
            .on_select(move |idx, window, cx| {
                if let Some(&engine_id) = engine_ids.get(idx) {
                    on_engine(engine_id, window, cx);
                }
            });

        let desc = if managed {
            kr_i18n::t!("settings-managed")
        } else if pending {
            kr_i18n::t!("settings-pending")
        } else {
            kr_i18n::t!("settings-search-help")
        };

        let row = SettingsRow::new(
            kr_i18n::t!("settings-default-search"),
            style.foreground,
            style.secondary,
        )
        .description(desc)
        .control(control);
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-search"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).row(row))
                .into_any_element(),
        );
    }

    let mut action_rows: Vec<AnyElement> = Vec::new();
    push_action_rows(
        &mut action_rows,
        &[(
            "settings-act-search",
            SettingsAction::ManageSearch,
            SettingsText::SettingsManageSearch,
        )],
        panel,
        style,
        &cb.on_action,
        cx,
    );
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }
    sections
}

/// Renders the Downloads Settings page (`settings_browser.cpp:779-787, 805-813`).
pub(crate) fn render_downloads(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &BrowserPageCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;
    let mut rows: Vec<AnyElement> = Vec::new();

    if browser.supports_control(SettingsControl::DownloadLocation)
        && let Some(snapshot) = browser.snapshot()
    {
        let managed = browser.managed(SettingsControl::DownloadLocation);
        let pending = browser
            .action
            .is_some_and(|a| a.value == SettingsAction::ChooseDownloadFolder);
        let can_change = browser.supports_action(SettingsAction::ChooseDownloadFolder)
            && browser.actionable
            && browser.action.is_none()
            && !managed;
        let desc = if managed {
            kr_i18n::t!("settings-managed")
        } else if pending {
            kr_i18n::t!("settings-pending")
        } else {
            SharedString::from(snapshot.download_location.clone())
        };
        let row = SettingsRow::new(
            kr_i18n::t!("settings-download-location"),
            style.foreground,
            style.secondary,
        )
        .description(desc);
        let row = if browser.supports_action(SettingsAction::ChooseDownloadFolder) {
            let hover_bg = cx.theme().palette.button_hover;
            let on_action = Rc::clone(&cb.on_action);
            let btn = div()
                .id("settings-change-download-folder")
                .role(Role::Button)
                .aria_label(kr_i18n::t!("settings-change-folder"))
                .flex_none()
                .min_h(SETTINGS.button_min_height)
                .px(SETTINGS.button_padding_inline)
                .py(SETTINGS.button_padding_block)
                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                .border(SETTINGS.border_width)
                .border_color(style.border)
                .bg(style.surface)
                .flex()
                .items_center()
                .justify_center()
                .text_size(cx.theme().scale_font(SETTINGS.body_size))
                .text_color(style.foreground)
                .when(!can_change, |el| el.opacity(0.45))
                .when(can_change, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(move |s| s.opacity(0.85))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_action(SettingsAction::ChooseDownloadFolder, window, cx);
                        })
                })
                .child(kr_i18n::t!("settings-change-folder"));
            row.control(btn)
        } else {
            row
        };
        rows.push(row.into_any_element());
    }

    if browser.supports_control(SettingsControl::AskDownloadLocation)
        && let Some(snapshot) = browser.snapshot()
    {
        let managed = browser.managed(SettingsControl::AskDownloadLocation);
        let pending = browser.pending(BrowserSetting::AskDownloadLocation);
        let enabled = browser.editable && !pending && !managed;
        let desc = if managed {
            Some("settings-managed")
        } else if pending {
            Some("settings-pending")
        } else {
            Some("settings-downloads-help")
        };
        let on_setting = Rc::clone(&cb.on_browser_setting);
        rows.push(toggle_row(
            "settings-ask-download-location",
            "settings-ask-download",
            desc,
            snapshot.ask_download_location,
            enabled,
            px(0.0),
            style,
            move |on, window, cx| {
                on_setting(
                    BrowserSetting::AskDownloadLocation,
                    u32::from(on),
                    window,
                    cx,
                );
            },
        ));
    }

    if !rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-downloads"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(rows))
                .into_any_element(),
        );
    }

    let mut action_rows: Vec<AnyElement> = Vec::new();
    push_action_rows(
        &mut action_rows,
        &[(
            "settings-act-downloads",
            SettingsAction::Downloads,
            SettingsText::SettingsMoreDownloads,
        )],
        panel,
        style,
        &cb.on_action,
        cx,
    );
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }
    sections
}

/// Renders the Languages Settings page (`entries.rs:224-235` + `local_models.rs`).
pub(crate) fn render_languages(
    panel: &SettingsPanel<'_>,
    local_models: &LocalModelsState,
    can_manage_models: bool,
    on_model_command: &LocalModelCommandHandler,
    style: SettingsStyle,
    cb: &BrowserPageCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections =
        render_local_models(local_models, can_manage_models, style, on_model_command, cx);
    let mut action_rows: Vec<AnyElement> = Vec::new();
    push_action_rows(
        &mut action_rows,
        &[
            (
                "settings-act-local-models",
                SettingsAction::LocalModels,
                SettingsText::SettingsLocalModels,
            ),
            (
                "settings-act-languages",
                SettingsAction::Languages,
                SettingsText::SettingsLanguageBrowser,
            ),
        ],
        panel,
        style,
        &cb.on_action,
        cx,
    );
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }
    sections
}

/// Renders the Accessibility Settings page (`entries.rs:236-241`).
pub(crate) fn render_accessibility(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &BrowserPageCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut action_rows: Vec<AnyElement> = Vec::new();
    push_action_rows(
        &mut action_rows,
        &[(
            "settings-act-accessibility",
            SettingsAction::Accessibility,
            SettingsText::SettingsAccessibilityBrowser,
        )],
        panel,
        style,
        &cb.on_action,
        cx,
    );
    if action_rows.is_empty() {
        Vec::new()
    } else {
        vec![
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        ]
    }
}

/// Renders the About Settings page (`settings_browser.cpp:788-843`).
pub(crate) fn render_about(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &BrowserPageCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;

    if browser.supports_control(SettingsControl::Version)
        && let Some(snapshot) = browser.snapshot()
    {
        let detailed = !snapshot.base_product.is_empty()
            && !snapshot.base_version.is_empty()
            && !snapshot.engine_product.is_empty()
            && !snapshot.engine_version.is_empty()
            && !snapshot.platform.is_empty();
        let title = if snapshot.product.is_empty() {
            kr_i18n::t!("settings-version")
        } else {
            SharedString::from(snapshot.product.clone())
        };
        let ui_label = kr_i18n::t!("settings-ui-version-label");
        let ui_version = env!("CARGO_PKG_VERSION");
        let row = if detailed {
            let text = format!(
                "{} {} ({} {})\n{} {} · {} {} · {}",
                snapshot.base_product,
                snapshot.base_version,
                snapshot.engine_product,
                snapshot.engine_version,
                snapshot.product,
                snapshot.version,
                ui_label,
                ui_version,
                snapshot.platform,
            );
            SettingsRow::new(title, style.foreground, style.secondary)
                .description(SharedString::from(text))
        } else {
            let build_label = kr_i18n::t!("settings-build");
            let desc = format!("{build_label}: {}", snapshot.build);
            let value_view = div()
                .flex_none()
                .text_size(cx.theme().scale_font(SETTINGS.body_size))
                .text_color(style.foreground)
                .child(SharedString::from(snapshot.version.clone()));
            SettingsRow::new(title, style.foreground, style.secondary)
                .description(SharedString::from(desc))
                .control(value_view)
        };
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .row(row)
                .into_any_element(),
        );
    }

    if browser.supports_control(SettingsControl::ReleaseNotes)
        && let Some(snapshot) = browser.snapshot()
    {
        let managed = browser.managed(SettingsControl::ReleaseNotes);
        let pending = browser.pending(BrowserSetting::ReleaseNotes);
        let enabled = browser.editable && !pending && !managed;
        let desc = if managed {
            Some("settings-managed")
        } else if pending {
            Some("settings-pending")
        } else {
            Some("settings-release-notes-detail")
        };
        let on_setting = Rc::clone(&cb.on_browser_setting);
        let row = toggle_row(
            "settings-release-notes",
            "settings-release-notes",
            desc,
            snapshot.show_release_notes,
            enabled,
            px(0.0),
            style,
            move |on, window, cx| {
                on_setting(BrowserSetting::ReleaseNotes, u32::from(on), window, cx);
            },
        );
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-updates"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(vec![row]))
                .into_any_element(),
        );
    }

    let mut action_rows: Vec<AnyElement> = Vec::new();
    push_action_rows(
        &mut action_rows,
        &[
            (
                "settings-act-about",
                SettingsAction::About,
                SettingsText::SettingsBrowserAbout,
            ),
            (
                "settings-act-credits",
                SettingsAction::Credits,
                SettingsText::SettingsCredits,
            ),
            (
                "settings-act-license",
                SettingsAction::License,
                SettingsText::SettingsLicense,
            ),
        ],
        panel,
        style,
        &cb.on_action,
        cx,
    );
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }
    sections
}

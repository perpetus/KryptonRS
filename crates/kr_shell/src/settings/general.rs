//! Settings General page: default browser, startup, tab behaviour, and
//! browser action links (`settings_browser.cpp:200-460`,
//! `settings_appearance.cpp:225-270`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Role, SharedString, Window, div, px};
use kr_core::{
    model::{
        appearance::{AppearanceEdit, NewTabBehavior, selected_new_tab_behavior},
        browser_services::DefaultBrowserFlag,
        browser_settings::{BrowserSetting, SettingsAction, SettingsControl, Startup},
        layout::LayoutFlag,
        settings::{LayoutEdit, SettingsSection},
        ui_text::{settings::SettingsText, tabs::TabsText},
    },
    presentation::settings::{
        layout::{LayoutOption, layout_option_available, layout_option_value},
        pages::SettingsPanel,
    },
};
use kr_ui::{
    ActiveTheme as _, ComboBox, ComboBoxItem, SettingsCard, SettingsRow, SettingsSectionView,
    tokens::settings::SETTINGS,
};

use super::control_style::SettingsControlFrame as _;
use super::{
    appearance_options::toggle_row, browser_rows, new_tab_start::new_tab_start_row,
    style::SettingsStyle,
};

pub(crate) type DropdownToggleHandler = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
pub(crate) type BrowserSettingHandler = Rc<dyn Fn(BrowserSetting, u32, &mut Window, &mut App)>;
pub(crate) type AppearanceEditHandler = Rc<dyn Fn(AppearanceEdit, &mut Window, &mut App)>;
pub(crate) type LayoutEditHandler = Rc<dyn Fn(LayoutEdit, &mut Window, &mut App)>;
pub(crate) type SettingsActionHandler = Rc<dyn Fn(SettingsAction, &mut Window, &mut App)>;

/// Actions emitted by controls on the General page.
#[derive(Clone)]
pub(crate) struct GeneralCallbacks {
    pub open_dropdown: Option<SharedString>,
    pub on_toggle_dropdown: DropdownToggleHandler,
    pub on_browser_setting: BrowserSettingHandler,
    pub on_appearance_edit: AppearanceEditHandler,
    pub on_layout_edit: LayoutEditHandler,
    pub on_action: SettingsActionHandler,
}

/// Renders the General Settings page.
pub(crate) fn render_general(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &GeneralCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;
    let services = panel.services;

    // 1. Default browser card
    if browser.supports_control(SettingsControl::DefaultBrowser) && services.default_browser_known {
        let flags = services.default_browser;
        let is_default = flags.has(DefaultBrowserFlag::IsDefault);
        let managed = flags.has(DefaultBrowserFlag::Managed)
            || browser.managed(SettingsControl::DefaultBrowser);
        let pending = flags.has(DefaultBrowserFlag::Pending)
            || browser
                .action
                .is_some_and(|a| a.value == SettingsAction::MakeDefault);
        let can_set = browser.default_actionable
            && flags.has(DefaultBrowserFlag::CanSet)
            && !is_default
            && !managed
            && !pending;
        let status_key = if is_default {
            "settings-is-default"
        } else {
            "settings-not-default"
        };
        let desc = if managed {
            kr_i18n::t!("settings-managed")
        } else if pending {
            kr_i18n::t!("settings-pending")
        } else {
            kr_i18n::text(status_key)
        };
        let on_action = Rc::clone(&cb.on_action);
        let hover_bg = cx.theme().palette.button_hover;
        let make_default = (!is_default).then(|| {
            div()
                .id("settings-make-default")
                .role(Role::Button)
                .aria_label(kr_i18n::t!("settings-make-default"))
                .flex_none()
                .settings_button_shape(&style)
                .border(SETTINGS.border_width)
                .border_color(if can_set { style.accent } else { style.border })
                .bg(if can_set { style.accent } else { style.surface })
                .flex()
                .items_center()
                .justify_center()
                .text_size(cx.theme().settings_font(SETTINGS.body_size))
                .text_color(if can_set {
                    style.accent_ink
                } else {
                    style.secondary
                })
                .when(!can_set, |el| el.opacity(0.45))
                .when(can_set, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.opacity(0.92))
                        .active(move |s| s.opacity(0.84))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_action(SettingsAction::MakeDefault, window, cx);
                        })
                })
                .when(!can_set && !style.high_contrast, |el| {
                    el.hover(move |s| s.bg(hover_bg))
                })
                .child(kr_i18n::t!("settings-make-default"))
        });
        let row = SettingsRow::new(
            kr_i18n::t!("settings-default-browser"),
            style.foreground,
            style.secondary,
        )
        .description(desc)
        .when_some(make_default, SettingsRow::control);
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-default-browser"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).row(row))
                .into_any_element(),
        );
    }

    // 2. Startup card
    if browser.supports_control(SettingsControl::Startup)
        && (browser.editable || browser.managed(SettingsControl::Startup))
    {
        let managed = browser.managed(SettingsControl::Startup);
        let pending = browser.pending(BrowserSetting::Startup);
        let enabled = browser.editable && !managed && !pending;
        let current = browser.snapshot().map_or(0usize, |s| match s.startup {
            Startup::NewTab => 0,
            Startup::Continue => 1,
            Startup::SpecificPages => 2,
        });
        let items = vec![
            ComboBoxItem::option(kr_i18n::t!("settings-startup-new")),
            ComboBoxItem::option(kr_i18n::t!("settings-startup-continue")),
            ComboBoxItem::option(kr_i18n::t!("settings-startup-pages")),
        ];
        let dropdown_id = SharedString::new_static("settings-startup");
        let open = cb.open_dropdown.as_ref() == Some(&dropdown_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_change = Rc::clone(&cb.on_browser_setting);
        let dd_id = dropdown_id.clone();
        let control = ComboBox::new(dropdown_id, kr_i18n::t!("settings-startup"), items)
            .selected(Some(current))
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
                if let Ok(value) = u32::try_from(idx) {
                    on_change(BrowserSetting::Startup, value, window, cx);
                }
            });
        let desc = if managed {
            kr_i18n::t!("settings-managed")
        } else if pending {
            kr_i18n::t!("settings-pending")
        } else {
            kr_i18n::t!("settings-startup-help")
        };
        let row = SettingsRow::new(
            kr_i18n::t!("settings-startup"),
            style.foreground,
            style.secondary,
        )
        .description(desc)
        .control(control);
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-startup"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).row(row))
                .into_any_element(),
        );
    }

    // 3. Tab behaviour card
    let mut tab_rows: Vec<AnyElement> = Vec::new();
    if panel.state.appearance_editable {
        let current = match selected_new_tab_behavior(panel.appearance) {
            NewTabBehavior::SearchBar => 0,
            NewTabBehavior::KryptonPage => 1,
            NewTabBehavior::StandardPage => 2,
        };
        let items = vec![
            ComboBoxItem::option(kr_i18n::t!("tabs-new-tab-opens-search-bar")),
            ComboBoxItem::option(kr_i18n::t!("tabs-new-tab-opens-page")),
            ComboBoxItem::option(kr_i18n::t!("tabs-new-tab-opens-standard-page")),
        ];
        let dropdown_id = SharedString::new_static("settings-new-tab-behavior");
        let open = cb.open_dropdown.as_ref() == Some(&dropdown_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_id = dropdown_id.clone();
        let control = ComboBox::new(dropdown_id, kr_i18n::t!("settings-new-tab-behavior"), items)
            .selected(Some(current))
            .open(open)
            .surface_color(style.surface)
            .border_color(style.border)
            .text_color(style.foreground)
            .secondary_color(style.secondary)
            .on_toggle_open(move |next, window, cx| {
                on_toggle(next.then(|| dd_id.clone()), window, cx);
            })
            .on_select(move |idx, window, cx| {
                let value = match idx {
                    1 => NewTabBehavior::KryptonPage,
                    2 => NewTabBehavior::StandardPage,
                    _ => NewTabBehavior::SearchBar,
                };
                on_edit(AppearanceEdit::NewTabBehavior(value), window, cx);
            });
        tab_rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-new-tab-behavior"),
                style.foreground,
                style.secondary,
            )
            .control(control)
            .into_any_element(),
        );
    }

    tab_rows.extend(new_tab_start_row(panel, style, cb));

    if panel.state.layout_editable
        && layout_option_available(panel.layout, LayoutOption::NewTabsAtTop)
        && let Some(at_top) = layout_option_value(panel.layout, LayoutOption::NewTabsAtTop)
    {
        let on_layout = Rc::clone(&cb.on_layout_edit);
        tab_rows.push(toggle_row(
            "settings-new-tabs-at-top",
            TabsText::NewTabsAtTop.fluent_id(),
            Some(TabsText::NewTabsAtTopHelp.fluent_id()),
            at_top,
            true,
            px(0.0),
            style,
            move |on, window, cx| on_layout(LayoutEdit::NewTabsAtTop(on), window, cx),
        ));
    }

    if browser.supports_control(SettingsControl::ArchiveInactiveTabs) {
        let managed = browser.managed(SettingsControl::ArchiveInactiveTabs);
        let pending = browser.pending(BrowserSetting::ArchiveInactiveTabs);
        let enabled = browser.editable && !managed && !pending;
        let current = browser
            .snapshot()
            .map_or(0usize, |s| (s.archive_inactive_tabs as usize).min(4));
        let items = vec![
            ComboBoxItem::option(kr_i18n::t!("settings-archive-never")),
            ComboBoxItem::option(kr_i18n::t!("settings-archive-after-12-hours")),
            ComboBoxItem::option(kr_i18n::t!("settings-archive-after-24-hours")),
            ComboBoxItem::option(kr_i18n::t!("settings-archive-after-7-days")),
            ComboBoxItem::option(kr_i18n::t!("settings-archive-after-30-days")),
        ];
        let dropdown_id = SharedString::new_static("settings-archive-inactive");
        let open = cb.open_dropdown.as_ref() == Some(&dropdown_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_change = Rc::clone(&cb.on_browser_setting);
        let dd_id = dropdown_id.clone();
        let control = ComboBox::new(
            dropdown_id,
            kr_i18n::t!("settings-archive-inactive-tabs"),
            items,
        )
        .selected(Some(current))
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
            if let Ok(value) = u32::try_from(idx) {
                on_change(BrowserSetting::ArchiveInactiveTabs, value, window, cx);
            }
        });
        let desc = if managed {
            kr_i18n::t!("settings-managed")
        } else if pending {
            kr_i18n::t!("settings-pending")
        } else {
            kr_i18n::t!("settings-archive-inactive-tabs-help")
        };
        tab_rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-archive-inactive-tabs"),
                style.foreground,
                style.secondary,
            )
            .description(desc)
            .control(control)
            .into_any_element(),
        );
    }

    if panel.state.layout_editable && browser.sleep_available {
        let sleep_enabled = panel.layout.flags.has(LayoutFlag::MiddleClickSleep);
        let current = usize::from(sleep_enabled);
        let items = vec![
            ComboBoxItem::option(kr_i18n::t!("tabs-middle-click-close")),
            ComboBoxItem::option(kr_i18n::t!("tabs-middle-click-sleep")),
        ];
        let dropdown_id = SharedString::new_static("settings-middle-click-pinned");
        let open = cb.open_dropdown.as_ref() == Some(&dropdown_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_layout = Rc::clone(&cb.on_layout_edit);
        let dd_id = dropdown_id.clone();
        let control = ComboBox::new(
            dropdown_id,
            kr_i18n::text(TabsText::MiddleClickPinned.fluent_id()),
            items,
        )
        .selected(Some(current))
        .open(open)
        .surface_color(style.surface)
        .border_color(style.border)
        .text_color(style.foreground)
        .secondary_color(style.secondary)
        .on_toggle_open(move |next, window, cx| {
            on_toggle(next.then(|| dd_id.clone()), window, cx);
        })
        .on_select(move |idx, window, cx| {
            on_layout(LayoutEdit::MiddleClickSleep(idx == 1), window, cx);
        });
        tab_rows.push(
            SettingsRow::new(
                kr_i18n::text(TabsText::MiddleClickPinned.fluent_id()),
                style.foreground,
                style.secondary,
            )
            .control(control)
            .into_any_element(),
        );
    }

    if !tab_rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-tab-behavior-group"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(tab_rows))
                .into_any_element(),
        );
    }

    // 4. Browser action links card (exact order from entries.rs)
    let action_items = [
        (
            "settings-act-startup",
            SettingsAction::ManageStartup,
            SettingsText::SettingsManageStartup,
        ),
        (
            "settings-act-import",
            SettingsAction::Import,
            SettingsText::SettingsImport,
        ),
        (
            "settings-act-perf",
            SettingsAction::Performance,
            SettingsText::SettingsPerformance,
        ),
        (
            "settings-act-system",
            SettingsAction::System,
            SettingsText::SettingsSystem,
        ),
        (
            "settings-act-reset",
            SettingsAction::Reset,
            SettingsText::SettingsReset,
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
            kr_core::presentation::settings::text::SettingsLabel::Settings(text),
            Some(
                kr_core::presentation::settings::text::SettingsLabel::Settings(
                    SettingsText::SettingsOpenBrowserHelp,
                ),
            ),
            action,
            enabled,
            pending,
            style,
            move |act, window, cx| on_action(act, window, cx),
            cx,
        ));
    }
    if !action_rows.is_empty() {
        let heading = kr_i18n::text(
            kr_core::presentation::settings::sections::SETTINGS_SECTIONS
                .iter()
                .find(|s| s.section == SettingsSection::General)
                .map_or("settings-general", |s| s.label.fluent_id()),
        );
        sections.push(
            SettingsSectionView::new(heading, style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(action_rows))
                .into_any_element(),
        );
    }

    sections
}

//! What the search bar of a new tab starts with, on the General page.

use std::rc::Rc;

use gpui::{AnyElement, IntoElement as _, SharedString};
use kr_core::{
    model::{
        browser_settings::{BrowserSetting, NewTabStart, SettingsControl},
        ui_text::assistant::AssistantText,
    },
    presentation::settings::pages::SettingsPanel,
};
use kr_i18n::t;
use kr_ui::{ComboBox, ComboBoxItem, SettingsRow};

use super::{general::GeneralCallbacks, style::SettingsStyle};

const CHOICES: [NewTabStart; 3] = [
    NewTabStart::Search,
    NewTabStart::Chat,
    NewTabStart::LastUsed,
];

/// The row below the one that says where a new tab opens. The browser offers it
/// only while the assistant is on.
pub(super) fn new_tab_start_row(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &GeneralCallbacks,
) -> Option<AnyElement> {
    let browser = panel.browser;
    let control = SettingsControl::NewTabStart;
    let current = browser.snapshot()?.new_tab_start;
    if !browser.supports_control(control) {
        return None;
    }
    let managed = browser.managed(control);
    let pending = browser.pending(BrowserSetting::NewTabStart);
    let items = vec![
        ComboBoxItem::option(t!("assistant-new-tab-search")),
        ComboBoxItem::option(t!("assistant-new-tab-chat")),
        ComboBoxItem::option(t!("assistant-new-tab-last-used")),
    ];
    let label = kr_i18n::text(AssistantText::NewTabStart.fluent_id());
    let id = SharedString::new_static("settings-new-tab-start");
    let toggled = id.clone();
    let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
    let on_change = Rc::clone(&cb.on_browser_setting);
    let choice = ComboBox::new(id.clone(), label.clone(), items)
        .selected(CHOICES.iter().position(|choice| *choice == current))
        .open(cb.open_dropdown.as_ref() == Some(&id))
        .enabled(browser.editable && !managed && !pending)
        .surface_color(style.surface)
        .border_color(style.border)
        .text_color(style.foreground)
        .secondary_color(style.secondary)
        .on_toggle_open(move |next, window, cx| {
            on_toggle(next.then(|| toggled.clone()), window, cx);
        })
        .on_select(move |index, window, cx| {
            if let Some(choice) = CHOICES.get(index) {
                on_change(BrowserSetting::NewTabStart, *choice as u32, window, cx);
            }
        });
    let help = if managed {
        t!("settings-managed")
    } else if pending {
        t!("settings-pending")
    } else {
        kr_i18n::text(AssistantText::NewTabStartHelp.fluent_id())
    };
    let row = SettingsRow::new(label, style.foreground, style.secondary)
        .description(help)
        .control(choice);
    Some(row.into_any_element())
}

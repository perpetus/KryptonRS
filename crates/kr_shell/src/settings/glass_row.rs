//! The liquid glass choice of Settings › Appearance › Theme.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, SharedString};
use kr_core::{
    model::{
        appearance::AppearanceEdit,
        glass::{GLASS_SUPPORTED, GlassMode},
    },
    presentation::settings::appearance::SETTINGS_GLASS_MODES,
};
use kr_ui::{ComboBox, ComboBoxItem, SettingsRow};

use super::{appearance_options::AppearanceCallbacks, style::SettingsStyle};

/// `None` where the system can't draw glass.
pub(crate) fn glass_row(
    mode: GlassMode,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> Option<AnyElement> {
    if !GLASS_SUPPORTED {
        return None;
    }
    let selected = SETTINGS_GLASS_MODES
        .iter()
        .position(|(choice, _)| *choice == mode);
    let items = SETTINGS_GLASS_MODES
        .iter()
        .map(|(_, text)| ComboBoxItem::option(kr_i18n::text(text.fluent_id())))
        .collect();
    let id = SharedString::new_static("settings-glass");
    let open = cb.open_dropdown.as_ref() == Some(&id);
    let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
    let on_edit = Rc::clone(&cb.on_appearance_edit);
    let key = id.clone();
    Some(
        SettingsRow::new(
            kr_i18n::t!("settings-glass"),
            style.foreground,
            style.secondary,
        )
        .description(kr_i18n::t!("glass-help"))
        .control(
            ComboBox::new(id, kr_i18n::t!("settings-glass"), items)
                .selected(selected)
                .open(open)
                .surface_color(style.surface)
                .border_color(style.border)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .on_toggle_open(move |next, window, cx| {
                    on_toggle(next.then(|| key.clone()), window, cx);
                })
                .on_select(move |index, window, cx| {
                    let mode = SETTINGS_GLASS_MODES
                        .get(index)
                        .map_or(GlassMode::Off, |(mode, _)| *mode);
                    on_edit(AppearanceEdit::GlassMode(mode), window, cx);
                }),
        )
        .into_any_element(),
    )
}

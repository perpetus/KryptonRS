//! The languages that pages can be translated to and from.

use gpui::prelude::*;
use gpui::{AnyElement, App, SharedString, div};
use kr_core::{
    model::local_models::LocalModelKind,
    presentation::settings::local_models::{ModelStatus, present_translation_packs},
};
use kr_ui::{SettingsCard, SettingsRow, SettingsSectionView, tokens::settings::SETTINGS};

use super::{LocalModelsPage, status_text};

pub(super) fn render(page: &LocalModelsPage<'_>, cx: &App) -> Option<AnyElement> {
    let style = page.style;
    let packs = present_translation_packs(page.state, page.choices.translation);
    let mut rows: Vec<AnyElement> = packs
        .present
        .iter()
        .map(|row| {
            SettingsRow::new(
                SharedString::from(row.language().to_owned()),
                style.foreground,
                style.secondary,
            )
            .description(status_text(row))
            .control(div().children(page.remove_button(row, cx)))
            .into_any_element()
        })
        .collect();

    if let Some(chosen) = packs.chosen {
        let label = kr_i18n::t!("settings-translation-add");
        let languages = packs
            .missing
            .iter()
            .map(|row| (row.id, SharedString::from(row.language().to_owned())));
        let control = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(SETTINGS.row_gap)
            .child(page.dropdown(
                "settings-translation-language",
                label.clone(),
                LocalModelKind::Translation,
                languages,
                chosen.id,
            ))
            .children(page.button(chosen, cx));
        let mut row = SettingsRow::new(label, style.foreground, style.secondary)
            .description(kr_i18n::t!("settings-translation-add-help"))
            .control(control);
        row = match chosen.status() {
            ModelStatus::Failed(_) => row.state(status_text(chosen)),
            ModelStatus::Missing => row.extra_description(status_text(chosen)),
            ModelStatus::InUse | ModelStatus::Downloaded | ModelStatus::Downloading(_) => row,
        };
        rows.push(row.into_any_element());
    }
    (!rows.is_empty()).then(|| {
        SettingsSectionView::new(
            kr_i18n::t!("settings-translation-section"),
            style.foreground,
        )
        .child(SettingsCard::new(style.surface, style.border).rows(rows))
        .into_any_element()
    })
}

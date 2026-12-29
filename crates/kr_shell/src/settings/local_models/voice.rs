//! The language and the quality of voice typing.

use gpui::prelude::*;
use gpui::{AnyElement, App, SharedString, div};
use kr_core::{
    model::local_models::{LocalModelKind, VoiceModelSize},
    presentation::settings::local_models::{ModelStatus, VoicePack, present_voice_packs},
};
use kr_ui::{SettingsCard, SettingsRow, SettingsSectionView, tokens::settings::SETTINGS};

use super::{LocalModelsPage, status_text};

pub(super) fn render(page: &LocalModelsPage<'_>, cx: &App) -> Option<AnyElement> {
    let style = page.style;
    let picker = present_voice_packs(page.state, page.choices.voice)?;
    let chosen = picker.chosen;
    let row = |label: SharedString| SettingsRow::new(label, style.foreground, style.secondary);

    let language = kr_i18n::t!("settings-voice-language");
    let mut rows = vec![
        row(language.clone())
            .description(kr_i18n::t!("settings-voice-language-help"))
            .control(page.dropdown(
                "settings-voice-language",
                language,
                LocalModelKind::Voice,
                picker.languages.iter().map(|pack| {
                    (
                        // The dropdown shows the language, whichever pack stands for it.
                        pack.row.id,
                        SharedString::from(pack.voice.language_name.clone()),
                    )
                }),
                chosen.row.id,
            ))
            .into_any_element(),
    ];
    if picker.qualities.len() > 1 {
        let quality = kr_i18n::t!("settings-voice-quality");
        rows.push(
            row(quality.clone())
                .description(quality_help(chosen.voice.size))
                .control(
                    page.dropdown(
                        "settings-voice-quality",
                        quality,
                        LocalModelKind::Voice,
                        picker
                            .qualities
                            .iter()
                            .map(|pack| (pack.row.id, quality_name(pack.voice.size))),
                        chosen.row.id,
                    ),
                )
                .into_any_element(),
        );
    }

    let status = status_text(chosen.row);
    let pack = row(kr_i18n::t!("settings-voice-pack"))
        .description(kr_i18n::t!("settings-model-voice-private-short"));
    let pack = match chosen.row.status() {
        ModelStatus::Failed(_) => pack.state(status),
        ModelStatus::InUse
        | ModelStatus::Downloaded
        | ModelStatus::Downloading(_)
        | ModelStatus::Missing => pack.extra_description(status),
    };
    rows.push(pack.control(buttons(page, chosen, cx)).into_any_element());

    rows.extend(picker.others.iter().map(|pack| {
        row(kr_i18n::t!(
            "settings-voice-other",
            language = pack.voice.language_name.clone(),
            quality = quality_name(pack.voice.size).to_string()
        ))
        .description(status_text(pack.row))
        .control(div().children(page.remove_button(pack.row, cx)))
        .into_any_element()
    }));
    Some(
        SettingsSectionView::new(kr_i18n::t!("settings-voice-section"), style.foreground)
            .child(SettingsCard::new(style.surface, style.border).rows(rows))
            .into_any_element(),
    )
}

/// The button of the chosen pack. One that is here but not in use can also go.
fn buttons(page: &LocalModelsPage<'_>, pack: VoicePack<'_>, cx: &App) -> AnyElement {
    let main = page.button(pack.row, cx);
    let remove = (pack.row.status() == ModelStatus::Downloaded
        && pack
            .row
            .flags
            .has(kr_core::model::local_models::LocalModelFlag::CanSelect))
    .then(|| page.remove_button(pack.row, cx))
    .flatten();
    div()
        .flex()
        .flex_row()
        .gap(SETTINGS.row_gap)
        .children(main)
        .children(remove)
        .into_any_element()
}

fn quality_name(size: VoiceModelSize) -> SharedString {
    match size {
        VoiceModelSize::Tiny => kr_i18n::t!("settings-voice-fast"),
        VoiceModelSize::Small => kr_i18n::t!("settings-voice-balanced"),
        VoiceModelSize::Medium => kr_i18n::t!("settings-voice-accurate"),
    }
}

fn quality_help(size: VoiceModelSize) -> SharedString {
    match size {
        VoiceModelSize::Tiny => kr_i18n::t!("settings-voice-fast-help"),
        VoiceModelSize::Small => kr_i18n::t!("settings-voice-balanced-help"),
        VoiceModelSize::Medium => kr_i18n::t!("settings-voice-accurate-help"),
    }
}

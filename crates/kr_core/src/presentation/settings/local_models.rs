//! What the Languages page shows of the translation and voice packs: the ones on
//! this device, and one dropdown each for the rest.

use crate::model::local_models::{
    LocalModelFlag, LocalModelKind, LocalModelRow, LocalModelsState, VoiceModelVariant,
};

/// The packs picked in the dropdowns. They only say what a button acts on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelChoices {
    pub translation: Option<u32>,
    pub voice: Option<u32>,
}

/// Where a pack stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStatus<'a> {
    InUse,
    Downloaded,
    Downloading(i32),
    Failed(&'a str),
    Missing,
}

impl LocalModelRow {
    /// Where this pack stands.
    #[must_use]
    pub fn status(&self) -> ModelStatus<'_> {
        if self.flags.has(LocalModelFlag::Installed) {
            if self.flags.has(LocalModelFlag::Active) {
                ModelStatus::InUse
            } else {
                ModelStatus::Downloaded
            }
        } else if self.progress >= 0 && self.error.is_empty() {
            ModelStatus::Downloading(self.progress.min(100))
        } else if self.error.is_empty() {
            ModelStatus::Missing
        } else {
            ModelStatus::Failed(&self.error)
        }
    }

    fn on_device(&self) -> bool {
        matches!(
            self.status(),
            ModelStatus::InUse | ModelStatus::Downloaded | ModelStatus::Downloading(_)
        )
    }

    /// The language a translation pack adds. An older browser only names the pair.
    #[must_use]
    pub fn language(&self) -> &str {
        if self.language.is_empty() {
            &self.name
        } else {
            &self.language
        }
    }
}

/// The languages that pages can be translated to and from.
#[derive(Debug, Default)]
pub struct TranslationPacks<'a> {
    /// On this device, or on their way.
    pub present: Vec<&'a LocalModelRow>,
    pub missing: Vec<&'a LocalModelRow>,
    /// The one of `missing` that Download gets.
    pub chosen: Option<&'a LocalModelRow>,
}

#[must_use]
pub fn present_translation_packs(
    state: &LocalModelsState,
    chosen: Option<u32>,
) -> TranslationPacks<'_> {
    let (mut present, mut missing): (Vec<_>, Vec<_>) = state
        .rows
        .iter()
        .filter(|row| row.kind == LocalModelKind::Translation)
        .partition(|row| row.on_device());
    for rows in [&mut present, &mut missing] {
        rows.sort_by_cached_key(|row| row.language().to_lowercase());
    }
    let chosen = missing
        .iter()
        .find(|row| chosen == Some(row.id))
        .or_else(|| missing.iter().find(|row| !row.error.is_empty()))
        .or_else(|| {
            missing
                .iter()
                .find(|row| row.flags.has(LocalModelFlag::Suggested))
        })
        .or_else(|| missing.first())
        .copied();
    TranslationPacks {
        present,
        missing,
        chosen,
    }
}

/// A voice pack with what it understands.
#[derive(Clone, Copy, Debug)]
pub struct VoicePack<'a> {
    pub row: &'a LocalModelRow,
    pub voice: &'a VoiceModelVariant,
}

/// The voice pack that the two dropdowns point at, and what else there is.
#[derive(Debug)]
pub struct VoicePicker<'a> {
    pub chosen: VoicePack<'a>,
    /// One pack for each language, which picking that language leads to.
    pub languages: Vec<VoicePack<'a>>,
    /// The packs of the chosen language, from the fastest to the most accurate.
    pub qualities: Vec<VoicePack<'a>>,
    /// The other packs on this device.
    pub others: Vec<VoicePack<'a>>,
}

#[must_use]
pub fn present_voice_packs(
    state: &LocalModelsState,
    chosen: Option<u32>,
) -> Option<VoicePicker<'_>> {
    let packs = || {
        state
            .rows
            .iter()
            .filter(|row| row.kind == LocalModelKind::Voice)
            .filter_map(|row| row.voice.as_ref().map(|voice| VoicePack { row, voice }))
    };
    let flagged = |flag| packs().find(|pack| pack.row.flags.has(flag));
    let chosen = packs()
        .find(|pack| chosen == Some(pack.row.id))
        .or_else(|| flagged(LocalModelFlag::Active))
        .or_else(|| flagged(LocalModelFlag::Suggested))
        .or_else(|| packs().next())?;

    let mut languages: Vec<VoicePack<'_>> = Vec::new();
    for pack in packs() {
        let known = languages
            .iter_mut()
            .find(|known| known.voice.language_tag == pack.voice.language_tag);
        match known {
            None => languages.push(pack),
            Some(known) if fits_better(pack, *known, chosen) => *known = pack,
            Some(_) => {}
        }
    }
    languages.sort_by_cached_key(|pack| pack.voice.language_name.to_lowercase());

    let mut qualities: Vec<VoicePack<'_>> = packs()
        .filter(|pack| pack.voice.language_tag == chosen.voice.language_tag)
        .collect();
    qualities.sort_by_key(|pack| pack.voice.size as u32);

    let others = packs()
        .filter(|pack| pack.row.id != chosen.row.id && pack.row.on_device())
        .collect();
    Some(VoicePicker {
        chosen,
        languages,
        qualities,
        others,
    })
}

/// Which of two packs a language stands for: the one shown, then one that is
/// already here, then the one of the same quality as the one shown.
fn fits_better(pack: VoicePack<'_>, than: VoicePack<'_>, chosen: VoicePack<'_>) -> bool {
    let rank = |pack: VoicePack<'_>| {
        (
            pack.row.id == chosen.row.id,
            pack.row.on_device(),
            pack.voice.size == chosen.voice.size,
        )
    };
    rank(pack) > rank(than)
}

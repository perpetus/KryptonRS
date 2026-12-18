//! The locales the app ships, and which one is active.

use std::sync::atomic::{AtomicUsize, Ordering};

use unic_langid::LanguageIdentifier;

/// A locale's Fluent files, embedded at build time.
pub(crate) struct Locale {
    /// Its language tag, such as `en-US`: the folder name under `assets/i18n`.
    pub(crate) tag: &'static str,
    /// Each file's name without `.ftl`, and its source.
    pub(crate) sources: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// English's index in [`LOCALES`]. The build script puts it first.
pub(crate) const ENGLISH: usize = 0;

static ACTIVE: AtomicUsize = AtomicUsize::new(ENGLISH);

pub(crate) fn active_index() -> usize {
    ACTIVE.load(Ordering::Relaxed)
}

/// The active locale's language tag.
#[must_use]
pub fn active_locale() -> &'static str {
    LOCALES.get(active_index()).unwrap_or(&LOCALES[ENGLISH]).tag
}

/// Makes the closest shipped locale to `tag` active, such as the browser's
/// interface language.
///
/// An exact match wins, then a locale with the same language, such as `pt-BR`
/// for `pt-PT`. Returns whether anything matched; if nothing did, English is
/// active.
pub fn set_locale(tag: &str) -> bool {
    let index = closest(tag);
    ACTIVE.store(index.unwrap_or(ENGLISH), Ordering::Relaxed);
    index.is_some()
}

fn closest(tag: &str) -> Option<usize> {
    let wanted: LanguageIdentifier = tag.parse().ok()?;
    let shipped = || {
        LOCALES.iter().enumerate().filter_map(|(index, locale)| {
            let language: LanguageIdentifier = locale.tag.parse().ok()?;
            Some((index, language))
        })
    };
    shipped()
        .find(|(_, language)| *language == wanted)
        .or_else(|| shipped().find(|(_, language)| language.language == wanted.language))
        .map(|(index, _)| index)
}

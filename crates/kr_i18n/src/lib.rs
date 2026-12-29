//! User-visible text, looked up by Fluent message id so it can be translated.
//!
//! Every message lives in a Fluent file under `assets/i18n/<locale>/`, one file
//! per area. English (`en-US`) carries every message. Another locale may lag
//! behind it, and a message it lacks falls back to English.
//!
//! Resolve text in `render`, never in a constructor, so a locale change shows
//! on the next frame. Log messages and error text stay in English and never
//! go through here.

mod argument;
mod kept;
mod locale;

use std::{
    borrow::Cow,
    collections::BTreeSet,
    sync::{Mutex, OnceLock},
};

use fluent_bundle::{FluentResource, FluentValue, concurrent::FluentBundle};
use gpui::SharedString;

pub use argument::Argument;
pub use fluent_bundle::FluentArgs;
pub use kept::KeptText;
pub use locale::{active_locale, set_locale};

use crate::locale::{ENGLISH, LOCALE_COUNT, LOCALES, active_index};

/// A locale's parsed messages. Concurrent, so it can live in a `static`.
type Bundle = FluentBundle<FluentResource>;

/// One bundle per locale, parsed the first time a lookup needs it. A normal run
/// only parses the active locale and English.
static BUNDLES: [OnceLock<Bundle>; LOCALE_COUNT] = [const { OnceLock::new() }; LOCALE_COUNT];

/// What `SYSTEM()` selects on in messages that name the system or its keys.
const SYSTEM: &str = if cfg!(target_os = "windows") {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux"
};

/// Ids already reported missing, so a message drawn every frame warns once.
static MISSING: Mutex<BTreeSet<Box<str>>> = Mutex::new(BTreeSet::new());

/// Looks up a message, filling in `name = value` arguments.
///
/// ```ignore
/// kr_i18n::t!("sidebar-new-tab")
/// kr_i18n::t!("downloads-count", count = 3)
/// ```
#[macro_export]
macro_rules! t {
    ($id:literal) => {{
        static TEXT: $crate::KeptText = $crate::KeptText::new();
        TEXT.get($id)
    }};
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut arguments = $crate::FluentArgs::new();
        $(
            arguments.set(stringify!($name), $crate::Argument::into_fluent($value));
        )+
        $crate::text_with($id, &arguments)
    }};
}

/// The message `id` in the active locale, or in English when the locale lacks
/// it. An id English lacks too comes back as itself, and is logged once.
#[must_use]
pub fn text(id: &str) -> SharedString {
    resolve(id, None)
}

/// Like [`text`], filling the message's placeables from `arguments`.
#[must_use]
pub fn text_with(id: &str, arguments: &FluentArgs) -> SharedString {
    resolve(id, Some(arguments))
}

fn resolve(id: &str, arguments: Option<&FluentArgs>) -> SharedString {
    let active = active_index();
    if let Some(text) = format(active, id, arguments) {
        return text;
    }
    if active != ENGLISH
        && let Some(text) = format(ENGLISH, id, arguments)
    {
        return text;
    }
    report_missing(id);
    SharedString::from(id.to_owned())
}

fn format(locale: usize, id: &str, arguments: Option<&FluentArgs>) -> Option<SharedString> {
    let bundle = BUNDLES
        .get(locale)?
        .get_or_init(|| bundle(LOCALES.get(locale).unwrap_or(&LOCALES[ENGLISH])));
    let pattern = bundle.get_message(id)?.value()?;
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, arguments, &mut errors);
    for error in &errors {
        log::warn!("i18n: cannot format {id}: {error}");
    }
    // Bundles live for the whole run, so a message with nothing filled in is
    // shared without a copy.
    Some(match text {
        Cow::Borrowed(text) => SharedString::new_static(text),
        Cow::Owned(text) => SharedString::from(text),
    })
}

fn bundle(locale: &locale::Locale) -> Bundle {
    let language = locale.tag.parse().unwrap_or_else(|error| {
        log::error!("i18n: {} isn't a language tag: {error}", locale.tag);
        unic_langid::LanguageIdentifier::default()
    });
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // Fluent would wrap every argument in direction marks. Arguments that
    // change direction are isolated where they're made instead, so ordinary
    // text stays clean.
    bundle.set_use_isolating(false);
    if let Err(error) = bundle.add_function("SYSTEM", |_, _| FluentValue::from(SYSTEM)) {
        log::error!("i18n: cannot add SYSTEM(): {error}");
    }
    for &(name, source) in locale.sources {
        let resource = match FluentResource::try_new(source.to_owned()) {
            Ok(resource) => resource,
            Err((resource, errors)) => {
                for error in errors {
                    log::error!("i18n: cannot parse {}/{name}.ftl: {error}", locale.tag);
                }
                resource
            }
        };
        if let Err(errors) = bundle.add_resource(resource) {
            for error in errors {
                log::error!("i18n: cannot load {}/{name}.ftl: {error}", locale.tag);
            }
        }
    }
    bundle
}

fn report_missing(id: &str) {
    let Ok(mut missing) = MISSING.lock() else {
        return;
    };
    if missing.insert(id.into()) {
        log::warn!("i18n: {id} is missing from English");
    }
}

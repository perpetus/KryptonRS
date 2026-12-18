//! Platform-neutral spell-checking contract consumed by [`crate::TextInput`].
//!
//! Platform edge crates (such as `kr_platform_win`, backed by Windows'
//! `ISpellCheckerFactory` / `ISpellChecker`) register an implementation via
//! [`init_spell_checker`], keeping `kr_ui` free of OS headers.

use std::{ops::Range, sync::Arc};

use gpui::{App, Global, Rgba, SharedString};

/// Maximum spelling suggestions shown in WinUI's proofing menu
/// (`TextBoxBase.cpp:5632`: `const uint8_t maxSuggestionCount = 3`).
pub const SPELL_SUGGESTION_MAX_COUNT: usize = 3;

/// Default misspelling squiggle colour (`HWRenderTarget.cpp:1159, 1175`:
/// opaque red `CFU_UNDERLINEWAVE` `#FFFF0000`).
pub const SPELL_SQUIGGLE_COLOR: Rgba = Rgba {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// Corrective action reported for a flagged text span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellErrorKind {
    /// Misspelled word (`CORRECTIVE_ACTION_GET_SUGGESTIONS` / `GCMF_SPELLING`).
    Misspelling,
    /// Repeated word (`CORRECTIVE_ACTION_DELETE` / `GCMF_SPELLING_REPEATEDWORD`).
    RepeatedWord,
    /// Word with a single direct replacement (`CORRECTIVE_ACTION_REPLACE`).
    Replace,
}

/// One spelling issue located in UTF-8 byte coordinates of the checked text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellError {
    pub range: Range<usize>,
    pub kind: SpellErrorKind,
    pub replacement: Option<SharedString>,
}

/// Asynchronous-friendly, thread-safe spell checker implemented by the host
/// platform edge crate.
///
/// All methods are designed to be called off the UI thread (on GPUI's
/// background executor) so checking never stalls rendering.
pub trait SpellChecker: Send + Sync + 'static {
    /// Checks `text` and returns flagged ranges in UTF-8 byte offsets.
    fn check(&self, text: &str) -> Vec<SpellError>;

    /// Returns up to `max_count` replacement suggestions for `word`.
    fn suggestions(&self, word: &str, max_count: usize) -> Vec<SharedString>;

    /// Adds `word` to the user's custom dictionary (`Add to dictionary`).
    fn add_to_dictionary(&self, word: &str);

    /// Ignores `word` for the remainder of the session (`Ignore`).
    fn ignore_word(&self, word: &str);
}

struct SpellCheckGlobal(Arc<dyn SpellChecker>);

impl Global for SpellCheckGlobal {}

/// Registers the platform spell checker for [`crate::TextInput`].
pub fn init_spell_checker(checker: Arc<dyn SpellChecker>, cx: &mut App) {
    cx.set_global(SpellCheckGlobal(checker));
}

/// Returns the active platform spell checker, if one has been registered.
#[must_use]
pub fn spell_checker(cx: &App) -> Option<Arc<dyn SpellChecker>> {
    cx.try_global::<SpellCheckGlobal>()
        .map(|global| Arc::clone(&global.0))
}

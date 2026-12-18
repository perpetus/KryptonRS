//! Windows Spell Checking API (`ISpellCheckerFactory` / `ISpellChecker`)
//! backend for `kr_ui::SpellChecker`.
//!
//! Runs a single lazily-spawned background MTA worker thread
//! (`CoInitializeEx(None, COINIT_MULTITHREADED)`):
//! - zero COM calls, threads, or memory until the first spell-checked input edits;
//! - zero cross-apartment COM pointer marshaling (the factory and checker live
//!   exclusively on the worker thread);
//! - zero UI-thread work and zero idle CPU (the thread parks on `rx.recv()`).

use std::sync::{
    Arc, OnceLock,
    mpsc::{self, Sender},
};

use gpui::SharedString;
use kr_ui::{SpellChecker, SpellError, SpellErrorKind};
use windows::{
    Win32::{
        Foundation::S_OK,
        Globalization::{
            CORRECTIVE_ACTION_DELETE, CORRECTIVE_ACTION_GET_SUGGESTIONS, CORRECTIVE_ACTION_REPLACE,
            GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, ISpellingError,
            SpellCheckerFactory,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
    },
    core::{PCWSTR, PWSTR},
};

const LOCALE_NAME_MAX_LENGTH: usize = 85;

enum SpellRequest {
    Check {
        text: String,
        reply: Sender<Vec<SpellError>>,
    },
    Suggest {
        word: String,
        max_count: usize,
        reply: Sender<Vec<SharedString>>,
    },
    Add {
        word: String,
    },
    Ignore {
        word: String,
    },
}

/// Windows spell checker backed by `ISpellChecker` on a lazy MTA worker thread.
#[derive(Default)]
pub struct WindowsSpellChecker {
    sender: OnceLock<Option<Sender<SpellRequest>>>,
}

impl WindowsSpellChecker {
    /// Creates a new lazily initialized Windows spell checker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sender: OnceLock::new(),
        }
    }

    fn worker(&self) -> Option<&Sender<SpellRequest>> {
        self.sender
            .get_or_init(|| {
                let (tx, rx) = mpsc::channel();
                match std::thread::Builder::new()
                    .name("kr-spellcheck".to_owned())
                    .spawn(move || run_worker(&rx))
                {
                    Ok(_) => Some(tx),
                    Err(err) => {
                        log::warn!("spell_check: failed to spawn worker thread: {err}");
                        None
                    }
                }
            })
            .as_ref()
    }
}

impl SpellChecker for WindowsSpellChecker {
    fn check(&self, text: &str) -> Vec<SpellError> {
        if text.is_empty() {
            return Vec::new();
        }
        let Some(tx) = self.worker() else {
            return Vec::new();
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(SpellRequest::Check {
                text: text.to_owned(),
                reply: reply_tx,
            })
            .is_err()
        {
            return Vec::new();
        }
        reply_rx.recv().unwrap_or_default()
    }

    fn suggestions(&self, word: &str, max_count: usize) -> Vec<SharedString> {
        if word.is_empty() || max_count == 0 {
            return Vec::new();
        }
        let Some(tx) = self.worker() else {
            return Vec::new();
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(SpellRequest::Suggest {
                word: word.to_owned(),
                max_count,
                reply: reply_tx,
            })
            .is_err()
        {
            return Vec::new();
        }
        reply_rx.recv().unwrap_or_default()
    }

    fn add_to_dictionary(&self, word: &str) {
        if word.is_empty() {
            return;
        }
        if let Some(tx) = self.worker() {
            drop(tx.send(SpellRequest::Add {
                word: word.to_owned(),
            }));
        }
    }

    fn ignore_word(&self, word: &str) {
        if word.is_empty() {
            return;
        }
        if let Some(tx) = self.worker() {
            drop(tx.send(SpellRequest::Ignore {
                word: word.to_owned(),
            }));
        }
    }
}

/// Registers [`WindowsSpellChecker`] with `kr_ui`.
pub fn init_spell_checker(cx: &mut gpui::App) {
    kr_ui::init_spell_checker(Arc::new(WindowsSpellChecker::new()), cx);
}

fn run_worker(rx: &mpsc::Receiver<SpellRequest>) {
    // SAFETY: Worker thread owns its own MTA apartment and balances CoUninitialize on exit.
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let checker = create_platform_checker();
    if checker.is_none() {
        log::info!("spell_check: Windows ISpellChecker unavailable for active locale");
    }

    while let Ok(request) = rx.recv() {
        match request {
            SpellRequest::Check { text, reply } => {
                let errors = checker
                    .as_ref()
                    .map_or_else(Vec::new, |c| check_text(c, &text));
                drop(reply.send(errors));
            }
            SpellRequest::Suggest {
                word,
                max_count,
                reply,
            } => {
                let suggestions = checker
                    .as_ref()
                    .map_or_else(Vec::new, |c| suggest_word(c, &word, max_count));
                drop(reply.send(suggestions));
            }
            SpellRequest::Add { word } => {
                if let Some(c) = checker.as_ref() {
                    let wide = to_wide_null(&word);
                    // SAFETY: `wide` is NUL-terminated for the duration of the call.
                    drop(unsafe { c.Add(PCWSTR(wide.as_ptr())) });
                }
            }
            SpellRequest::Ignore { word } => {
                if let Some(c) = checker.as_ref() {
                    let wide = to_wide_null(&word);
                    // SAFETY: `wide` is NUL-terminated for the duration of the call.
                    drop(unsafe { c.Ignore(PCWSTR(wide.as_ptr())) });
                }
            }
        }
    }

    drop(checker);
    if com_ok {
        // SAFETY: Matches successful CoInitializeEx on this worker thread.
        unsafe { CoUninitialize() };
    }
}

fn create_platform_checker() -> Option<ISpellChecker> {
    // SAFETY: Running inside an initialized MTA on the worker thread.
    let factory: ISpellCheckerFactory =
        unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;

    let mut candidates = Vec::with_capacity(2);
    if let Some(user_locale) = user_default_locale() {
        candidates.push(user_locale);
    }
    candidates.push("en-US".to_owned());

    for tag in &candidates {
        let wide = to_wide_null(tag);
        // SAFETY: `wide` is NUL-terminated.
        let supported = unsafe { factory.IsSupported(PCWSTR(wide.as_ptr())) }
            .is_ok_and(windows::core::BOOL::as_bool);
        if supported {
            // SAFETY: `wide` is NUL-terminated and `IsSupported` returned true.
            if let Ok(checker) = unsafe { factory.CreateSpellChecker(PCWSTR(wide.as_ptr())) } {
                return Some(checker);
            }
        }
    }

    // Fall back to the first OS-installed spell-checker language if neither the
    // user locale nor en-US is installed.
    // SAFETY: `factory` is a valid COM interface on the active MTA thread.
    if let Ok(langs) = unsafe { factory.SupportedLanguages() } {
        let mut buf = [PWSTR::null(); 1];
        let mut fetched = 0_u32;
        // SAFETY: `buf` has space for 1 `PWSTR` and `fetched` is a valid out pointer.
        let next_ok = unsafe { langs.Next(&mut buf, Some(&raw mut fetched)) }.is_ok();
        let [first] = buf;
        if next_ok && fetched == 1 && !first.is_null() {
            // SAFETY: `first` is a NUL-terminated CoTaskMem wide string returned by `Next`.
            let checker = unsafe { factory.CreateSpellChecker(PCWSTR(first.0)) }.ok();
            // SAFETY: `first` was allocated by `IEnumString::Next` via CoTaskMem.
            unsafe { CoTaskMemFree(Some(first.0.cast())) };
            return checker;
        }
    }

    None
}

fn user_default_locale() -> Option<String> {
    let mut buf = [0_u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: Buffer has LOCALE_NAME_MAX_LENGTH UTF-16 elements.
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len <= 1 {
        return None;
    }
    let count = usize::try_from(len).ok()?.saturating_sub(1);
    let slice = buf.get(..count)?;
    String::from_utf16(slice).ok()
}

fn check_text(checker: &ISpellChecker, text: &str) -> Vec<SpellError> {
    let wide = to_wide_null(text);
    // SAFETY: `wide` is NUL-terminated for the duration of `ComprehensiveCheck`.
    let check_result = unsafe { checker.ComprehensiveCheck(PCWSTR(wide.as_ptr())) }.or_else(|_| {
        // SAFETY: `wide` is NUL-terminated for the duration of `Check`.
        unsafe { checker.Check(PCWSTR(wide.as_ptr())) }
    });
    let Ok(errors_enum) = check_result else {
        return Vec::new();
    };

    let mut out = Vec::new();
    loop {
        let mut next_err: Option<ISpellingError> = None;
        // SAFETY: `next_err` is a valid out-pointer for `IEnumSpellingError::Next`.
        let hr = unsafe { errors_enum.Next(&raw mut next_err) };
        if hr != S_OK {
            break;
        }
        let Some(err) = next_err else {
            break;
        };
        // SAFETY: `err` is a valid `ISpellingError` returned by `Next`.
        let Ok(action) = (unsafe { err.CorrectiveAction() }) else {
            continue;
        };
        let kind = match action {
            CORRECTIVE_ACTION_GET_SUGGESTIONS => SpellErrorKind::Misspelling,
            CORRECTIVE_ACTION_DELETE => SpellErrorKind::RepeatedWord,
            CORRECTIVE_ACTION_REPLACE => SpellErrorKind::Replace,
            _ => continue,
        };
        // SAFETY: `err` is a valid `ISpellingError`.
        let Ok(start_u16) = (unsafe { err.StartIndex() }) else {
            continue;
        };
        // SAFETY: `err` is a valid `ISpellingError`.
        let Ok(len_u16) = (unsafe { err.Length() }) else {
            continue;
        };
        if len_u16 == 0 {
            continue;
        }
        let Some(range) = utf16_range_to_utf8(text, start_u16 as usize, len_u16 as usize) else {
            continue;
        };
        let replacement = if kind == SpellErrorKind::Replace {
            // SAFETY: `err` is a valid `ISpellingError`.
            unsafe { err.Replacement() }.ok().and_then(|pw| {
                if pw.is_null() {
                    None
                } else {
                    // SAFETY: `pw` is a non-null NUL-terminated CoTaskMem string.
                    let s = unsafe { pw.to_string() }.ok().map(SharedString::from);
                    // SAFETY: `pw` was allocated by `ISpellingError::Replacement` via CoTaskMem.
                    unsafe { CoTaskMemFree(Some(pw.0.cast())) };
                    s
                }
            })
        } else {
            None
        };
        out.push(SpellError {
            range,
            kind,
            replacement,
        });
    }
    out
}

fn suggest_word(checker: &ISpellChecker, word: &str, max_count: usize) -> Vec<SharedString> {
    let wide = to_wide_null(word);
    // SAFETY: `wide` is NUL-terminated.
    let Ok(enum_str) = (unsafe { checker.Suggest(PCWSTR(wide.as_ptr())) }) else {
        return Vec::new();
    };
    let mut results = Vec::with_capacity(max_count);
    while results.len() < max_count {
        let mut buf = [PWSTR::null(); 1];
        let mut fetched = 0_u32;
        // SAFETY: `buf` holds 1 `PWSTR` and `fetched` is a valid out pointer.
        let hr = unsafe { enum_str.Next(&mut buf, Some(&raw mut fetched)) };
        let [first] = buf;
        if hr.is_err() || fetched == 0 || first.is_null() {
            break;
        }
        // SAFETY: `first` is a non-null NUL-terminated CoTaskMem wide string.
        if let Ok(s) = unsafe { first.to_string() } {
            results.push(SharedString::from(s));
        }
        // SAFETY: `first` was allocated by `IEnumString::Next` via CoTaskMem.
        unsafe { CoTaskMemFree(Some(first.0.cast())) };
    }
    results
}

fn to_wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16_range_to_utf8(
    text: &str,
    start_u16: usize,
    len_u16: usize,
) -> Option<std::ops::Range<usize>> {
    let end_u16 = start_u16.checked_add(len_u16)?;
    let mut u16_pos = 0_usize;
    let mut start_u8 = None;
    let mut end_u8 = None;

    for (byte_idx, ch) in text.char_indices() {
        if u16_pos == start_u16 {
            start_u8 = Some(byte_idx);
        }
        u16_pos += ch.len_utf16();
        if u16_pos == end_u16 {
            end_u8 = Some(byte_idx + ch.len_utf8());
            break;
        }
    }

    let start = start_u8?;
    let end = end_u8.unwrap_or(text.len());
    (start < end && text.is_char_boundary(start) && text.is_char_boundary(end))
        .then_some(start..end)
}

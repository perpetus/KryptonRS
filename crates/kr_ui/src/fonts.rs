//! Off-thread SHA-256 verification and GPUI registration for Krypton's seven
//! pinned OFL variable interface fonts (`assets/fonts/`).
//!
//! Matches KryptonUI's `windowsMain/cpp/native_typography.cpp:80-117`:
//! - Never reads or hashes font files on the UI thread.
//! - Verifies exact byte length and SHA-256 digest against [`BUNDLED_FONTS`]
//!   before calling `TextSystem::add_fonts` on the background executor (GPUI's
//!   `TextSystem` is `Arc<TextSystem>` `Send + Sync`, so DirectWrite's
//!   `CreateInMemoryFontFileReference` + `CreateFontCollectionFromFontSet` run
//!   off the UI thread too).
//! - On any failure (missing file, size mismatch, SHA-256 mismatch, or platform
//!   font-registration error), marks the font permanently [`BundledFontState::Failed`]
//!   and falls back to Default without retrying.

use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;

use gpui::{App, Global};
use sha2::{Digest as _, Sha256};

use crate::typography::{BUNDLED_FONTS, BundledFontSpec};

/// Lifecycle state of one bundled OFL font in [`BundledFontLoader`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BundledFontState {
    #[default]
    Unloaded,
    Loading,
    Ready,
    /// Integrity check or registration failed; falls back to Default with no retry.
    Failed,
}

/// Process-wide off-thread loader for [`BUNDLED_FONTS`].
pub struct BundledFontLoader {
    search_roots: Vec<PathBuf>,
    states: [BundledFontState; BUNDLED_FONTS.len()],
}

impl Global for BundledFontLoader {}

impl BundledFontLoader {
    /// Installs the bundled font loader with ordered root directories containing
    /// `fonts/<slug>/<slug>-variable.ttf` (for example the executable directory
    /// first, and the repository `assets/` directory in development builds).
    pub fn init(search_roots: Vec<PathBuf>, cx: &mut App) {
        cx.set_global(Self {
            search_roots,
            states: [BundledFontState::Unloaded; BUNDLED_FONTS.len()],
        });
    }

    /// Returns the current state for the bundled font matching `name` or `family`.
    #[must_use]
    pub fn state_for(name_or_family: &str, cx: &App) -> BundledFontState {
        let Some(index) = find_bundled_index(name_or_family) else {
            return BundledFontState::Failed;
        };
        cx.try_global::<Self>()
            .and_then(|loader| loader.states.get(index).copied())
            .unwrap_or(BundledFontState::Unloaded)
    }

    /// Requests off-thread verification and registration of the bundled font
    /// matching `name` or `family` (e.g. `"Inter"` or `"Inter Variable"`).
    ///
    /// Returns the immediate state:
    /// - [`BundledFontState::Ready`]: already verified and registered in GPUI's
    ///   `TextSystem`.
    /// - [`BundledFontState::Loading`]: background task started (or already in
    ///   flight); refreshes windows once ready.
    /// - [`BundledFontState::Failed`]: unknown font, or a prior attempt failed
    ///   (no retry; caller falls back to Default).
    pub fn ensure_loaded(name_or_family: &str, cx: &mut App) -> BundledFontState {
        let Some(index) = find_bundled_index(name_or_family) else {
            return BundledFontState::Failed;
        };
        if !cx.has_global::<Self>() {
            Self::init(default_search_roots(), cx);
        }

        let Some(current) = cx.global::<Self>().states.get(index).copied() else {
            return BundledFontState::Failed;
        };
        if current != BundledFontState::Unloaded {
            return current;
        }

        if let Some(slot) = cx.global_mut::<Self>().states.get_mut(index) {
            *slot = BundledFontState::Loading;
        }
        let roots = cx.global::<Self>().search_roots.clone();
        let Some(&spec) = BUNDLED_FONTS.get(index) else {
            return BundledFontState::Failed;
        };
        let text_system = cx.text_system().clone();

        let task = cx
            .background_executor()
            .spawn(async move { verify_and_register_off_thread(spec, &roots, &text_system) });

        cx.spawn(async move |cx| {
            let ok = task.await;
            cx.update(|cx| {
                if cx.has_global::<Self>()
                    && let Some(slot) = cx.global_mut::<Self>().states.get_mut(index)
                {
                    *slot = if ok {
                        BundledFontState::Ready
                    } else {
                        BundledFontState::Failed
                    };
                }
                if ok {
                    cx.refresh_windows();
                }
            });
        })
        .detach();

        BundledFontState::Loading
    }
}

fn find_bundled_index(name_or_family: &str) -> Option<usize> {
    BUNDLED_FONTS.iter().position(|spec| {
        spec.name.eq_ignore_ascii_case(name_or_family)
            || spec.family.eq_ignore_ascii_case(name_or_family)
    })
}

fn default_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_path_buf());
        roots.push(dir.join("assets"));
    }
    roots
}

fn verify_and_register_off_thread(
    spec: BundledFontSpec,
    roots: &[PathBuf],
    text_system: &gpui::TextSystem,
) -> bool {
    let Some(path) = roots
        .iter()
        .map(|root| root.join(spec.runtime_path))
        .find(|candidate| candidate.is_file())
    else {
        log::warn!(
            "fonts: bundled font '{}' ({}) not found in configured search roots; falling back to Default",
            spec.name,
            spec.runtime_path
        );
        return false;
    };

    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            log::warn!(
                "fonts: failed to read bundled font '{}' at {}: {error}; falling back to Default",
                spec.name,
                path.display()
            );
            return false;
        }
    };

    if bytes.len() != spec.bytes {
        log::warn!(
            "fonts: bundled font '{}' size mismatch (expected {} bytes, got {}); falling back to Default",
            spec.name,
            spec.bytes,
            bytes.len()
        );
        return false;
    }

    let digest = sha256_hex(&bytes);
    if digest != spec.sha256 {
        log::warn!(
            "fonts: bundled font '{}' SHA-256 mismatch (expected {}, got {digest}); falling back to Default",
            spec.name,
            spec.sha256
        );
        return false;
    }

    if let Err(error) = text_system.add_fonts(vec![Cow::Owned(bytes)]) {
        log::warn!(
            "fonts: GPUI TextSystem::add_fonts failed for '{}': {error:?}; falling back to Default",
            spec.name
        );
        return false;
    }

    log::info!(
        "fonts: verified and registered bundled font '{}' ({}) off the UI thread",
        spec.name,
        spec.family
    );
    true
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        if let (Some(hi), Some(lo)) = (
            char::from_digit(u32::from(byte >> 4), 16),
            char::from_digit(u32::from(byte & 0x0f), 16),
        ) {
            hex.push(hi);
            hex.push(lo);
        }
    }
    hex
}

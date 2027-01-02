//! Profile-local loading, consent, and per-window plugin presentation.

pub(crate) mod catalog;
mod files;
mod input;
mod json;
pub(crate) mod mount;
pub(crate) mod profile;
pub(crate) mod slots;
mod source;
mod view;

pub(crate) use input::{register_input, track_session};
pub use source::{Draft, DraftAsset, DraftDecision, DraftResult, InstalledDraft};

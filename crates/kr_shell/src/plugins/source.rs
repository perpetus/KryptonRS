//! Host-facing draft data with no toolkit handles.

use kr_core::plugin::manifest::Problem;

/// One proposed image file, supplied by the host.
#[derive(Clone, Debug)]
pub struct DraftAsset {
    /// Relative filename referenced by image nodes.
    pub name: String,
    /// The bounded raster payload.
    pub bytes: Vec<u8>,
}

/// A manifest and its in-memory assets. The draft ID is the host's correlation key.
#[derive(Clone, Debug)]
pub struct Draft {
    pub request: u64,
    pub json: String,
    pub assets: Vec<DraftAsset>,
}

/// Validation and review availability.
#[derive(Clone, Debug)]
pub enum DraftResult {
    Problems(Vec<Problem>),
    WaitingForUser,
    Unavailable,
}

/// Terminal decision as reported back to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftDecision {
    Kept,
    Declined,
    Reverted,
}

/// An installed AI-authored plugin's editable manifest.
#[derive(Clone, Debug)]
pub struct InstalledDraft {
    pub id: String,
    pub json: String,
}

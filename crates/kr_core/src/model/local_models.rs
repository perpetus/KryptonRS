use crate::core::flags::{Flag, Flags};

/// Browser capability supplied by an installed model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LocalModelKind {
    Translation = 0,
    Voice = 1,
}

/// Intent for a browser-owned local model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LocalModelCommand {
    Download = 0,
    Remove = 1,
    Select = 2,
}

/// Installation, usability and available actions for a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LocalModelFlag {
    Installed = 1 << 0,
    Active = 1 << 1,
    CanDownload = 1 << 2,
    CanRemove = 1 << 3,
    CanSelect = 1 << 4,
    ShowFirstUse = 1 << 5,
    Suggested = 1 << 6,
}

impl Flag for LocalModelFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Download size class of a voice model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum VoiceModelSize {
    Tiny = 1,
    Small = 2,
    Medium = 3,
}

/// Display information for a language-specific voice model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceModelVariant {
    pub language_tag: String,
    pub language_name: String,
    pub family: String,
    pub size: VoiceModelSize,
}

/// A catalog row supplied by the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModelRow {
    pub id: u32,
    pub kind: LocalModelKind,
    pub flags: Flags<LocalModelFlag>,
    pub progress: i32,
    pub download_bytes: u64,
    pub name: String,
    /// The language on its own, when the browser sends it.
    pub language: String,
    pub error: String,
    pub voice: Option<VoiceModelVariant>,
}

/// The model catalog and whether the browser is refreshing it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalModelsState {
    pub rows: Vec<LocalModelRow>,
    pub checking: bool,
}

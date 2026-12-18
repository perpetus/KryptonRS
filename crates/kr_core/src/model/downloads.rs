use crate::core::{
    flags::{Flag, Flags},
    ids::{DownloadId, ImageId},
};
use crate::model::library_history::DownloadFileGroup;

/// Browser-reported download lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum DownloadState {
    #[default]
    InProgress,
    Paused,
    Complete,
    Cancelled,
    Failed,
}

/// Download presentation and eligibility flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum DownloadFlag {
    ProgressKnown = 1 << 0,
    FileExists = 1 << 1,
    OpenWhenDone = 1 << 2,
    Blocked = 1 << 3,
    Started = 1 << 4,
}

impl Flag for DownloadFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Browser operation on a download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum DownloadCommand {
    Open,
    Cancel,
    ShowInFolder,
    Remove,
}

/// Browser-owned download record.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: DownloadId,
    pub state: DownloadState,
    pub flags: Flags<DownloadFlag>,
    pub progress: f32,
    pub file_name: String,
    pub status: String,
    pub icon: Option<ImageId>,
    pub file_path: String,
    pub file_group: DownloadFileGroup,
    pub time_ms: i64,
    pub source_host: String,
}

impl Download {
    /// Failed and cancelled entries may be removed individually.
    #[must_use]
    pub const fn can_remove(&self) -> bool {
        matches!(self.state, DownloadState::Cancelled | DownloadState::Failed)
    }

    /// Only unblocked, completed downloads with an existing file can be dragged.
    #[must_use]
    pub fn can_drag_file(&self) -> bool {
        matches!(self.state, DownloadState::Complete)
            && self.flags.has(DownloadFlag::FileExists)
            && !self.flags.has(DownloadFlag::Blocked)
            && !self.file_path.is_empty()
    }

    /// The transfer is in progress or stopped with resumable data.
    #[must_use]
    pub const fn pending(&self) -> bool {
        matches!(
            self.state,
            DownloadState::InProgress | DownloadState::Paused
        )
    }
}

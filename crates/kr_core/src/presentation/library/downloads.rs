//! Sidebar download stack and Library download row data.

use crate::metrics::library::MAX_STACK_DOWNLOADS;
use crate::model::{
    downloads::{Download, DownloadFlag, DownloadState},
    ui_text::downloads::DownloadsText,
};
use crate::state::library::LibraryState;

/// Show a local phrase in place of host status for an open-when-done transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatus<'a> {
    Host(&'a str),
    Localized(DownloadsText),
}

/// The transfer record and the capabilities displayed by its row.
#[derive(Clone, Copy, Debug)]
pub struct DownloadRow<'a> {
    pub value: &'a Download,
    pub status: DownloadStatus<'a>,
    pub progress: Option<f32>,
    pub pending: bool,
    pub can_cancel: bool,
    pub can_show: bool,
    pub can_remove: bool,
    pub can_open: bool,
    pub drag_path: Option<&'a str>,
}

/// Completed downloads whose files are gone do not appear in either surface.
#[must_use]
pub fn present_download(value: &Download) -> Option<DownloadRow<'_>> {
    let has_file = value.flags.has(DownloadFlag::FileExists);
    if value.state == DownloadState::Complete && !has_file {
        return None;
    }
    let running = value.state == DownloadState::InProgress;
    Some(DownloadRow {
        value,
        status: if running && value.flags.has(DownloadFlag::OpenWhenDone) {
            DownloadStatus::Localized(DownloadsText::DownloadOpenWhenDone)
        } else {
            DownloadStatus::Host(&value.status)
        },
        progress: value
            .flags
            .has(DownloadFlag::ProgressKnown)
            .then_some(value.progress),
        pending: value.pending(),
        can_cancel: running,
        can_show: value.state == DownloadState::Complete && has_file,
        can_remove: value.can_remove(),
        can_open: !running || value.flags.has(DownloadFlag::Blocked),
        drag_path: value.can_drag_file().then_some(value.file_path.as_str()),
    })
}

/// The four newest visible downloads, drawn oldest first.
#[derive(Debug, Default)]
pub struct DownloadStack<'a> {
    rows: [Option<DownloadRow<'a>>; MAX_STACK_DOWNLOADS],
    first: usize,
    pub start_serial: u64,
    pub downloading: bool,
    pub progress: f32,
}

impl<'a> DownloadStack<'a> {
    /// Return just the populated stack rows.
    pub fn rows(&self) -> impl Iterator<Item = DownloadRow<'a>> + '_ {
        self.rows.split_at(self.first).1.iter().flatten().copied()
    }
}

/// Use the newest visible download for the badge and progress information.
#[must_use]
#[expect(
    clippy::indexing_slicing,
    reason = "The fixed stack count bounds the slot as it fills backwards"
)]
pub fn present_download_stack(state: &LibraryState) -> DownloadStack<'_> {
    let mut stack = DownloadStack {
        first: MAX_STACK_DOWNLOADS,
        start_serial: state.download_start_serial,
        ..DownloadStack::default()
    };
    for row in state
        .downloads()
        .iter()
        .rev()
        .filter_map(present_download)
        .take(MAX_STACK_DOWNLOADS)
    {
        stack.first -= 1;
        stack.rows[stack.first] = Some(row);
    }
    if let Some(newest) = stack.rows.last().copied().flatten()
        && newest.pending
    {
        stack.downloading = true;
        stack.progress = newest.progress.unwrap_or(0.0);
    }
    stack
}

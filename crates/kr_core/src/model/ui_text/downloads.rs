/// Messages for downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadsText {
    DownloadOpenWhenDone,
    DownloadCancel,
    DownloadShow,
    DownloadRemove,
}

impl DownloadsText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::DownloadOpenWhenDone => "downloads-download-open-when-done",
            Self::DownloadCancel => "downloads-download-cancel",
            Self::DownloadShow => "downloads-download-show",
            Self::DownloadRemove => "downloads-download-remove",
        }
    }
}

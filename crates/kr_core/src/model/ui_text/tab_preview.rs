/// Messages for tab preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPreviewText {
    MemoryUsage,
    MemoryEstimated,
    MemoryUnavailable,
    MemoryValue,
    MemoryWithLabel,
    StatusSeparator,
    PreviewUnavailable,
    PagePreview,
    PreviewSample,
    Sleeping,
    TabLoading,
    PlayingAudio,
    AudioMuted,
    TabCrashed,
    Recording,
    Capturing,
    Bytes,
    Kilobytes,
    Megabytes,
    Gigabytes,
    Terabytes,
    Petabytes,
    Exabytes,
    TabIconEditor,
}

impl TabPreviewText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::MemoryUsage => "tab-preview-memory-usage",
            Self::MemoryEstimated => "tab-preview-memory-estimated",
            Self::MemoryUnavailable => "tab-preview-memory-unavailable",
            Self::MemoryValue => "tab-preview-memory-value",
            Self::MemoryWithLabel => "tab-preview-memory-with-label",
            Self::StatusSeparator => "tab-preview-status-separator",
            Self::PreviewUnavailable => "tab-preview-preview-unavailable",
            Self::PagePreview => "tab-preview-page-preview",
            Self::PreviewSample => "tab-preview-preview-sample",
            Self::Sleeping => "tab-preview-tab-sleeping",
            Self::TabLoading => "tab-preview-tab-loading",
            Self::PlayingAudio => "tab-preview-playing-audio",
            Self::AudioMuted => "tab-preview-audio-muted",
            Self::TabCrashed => "tab-preview-tab-crashed",
            Self::Recording => "tab-preview-tab-recording",
            Self::Capturing => "tab-preview-tab-capturing",
            Self::Bytes => "tab-preview-memory-bytes",
            Self::Kilobytes => "tab-preview-memory-kilobytes",
            Self::Megabytes => "tab-preview-memory-megabytes",
            Self::Gigabytes => "tab-preview-memory-gigabytes",
            Self::Terabytes => "tab-preview-memory-terabytes",
            Self::Petabytes => "tab-preview-memory-petabytes",
            Self::Exabytes => "tab-preview-memory-exabytes",
            Self::TabIconEditor => "tab-preview-tab-icon-editor",
        }
    }
}

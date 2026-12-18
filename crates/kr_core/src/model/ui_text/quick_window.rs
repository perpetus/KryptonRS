/// Messages for quick window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickWindowText<'a> {
    PromoteQuickWindow,
    QuickWindowOpenIn { workspace: &'a str },
    QuickWindowOpenInKrypton,
    QuickWindowChooseSpace,
    QuickWindowIntroPrefix { workspace: &'a str },
    QuickWindowName,
    QuickWindowIntro,
    QuickWindowIntroWithShortcut { shortcut: &'a str },
    QuickWindowDismissIntro,
    QuickWindowDismissDownload,
}

impl QuickWindowText<'_> {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::PromoteQuickWindow => "quick-window-promote-quick-window",
            Self::QuickWindowOpenIn { .. } => "quick-window-open-in",
            Self::QuickWindowOpenInKrypton => "quick-window-open-in-krypton",
            Self::QuickWindowChooseSpace => "quick-window-choose-space",
            Self::QuickWindowIntroPrefix { .. } => "quick-window-intro-prefix",
            Self::QuickWindowName => "quick-window-name",
            Self::QuickWindowIntro => "quick-window-intro",
            Self::QuickWindowIntroWithShortcut { .. } => "quick-window-intro-with-shortcut",
            Self::QuickWindowDismissIntro => "quick-window-dismiss-intro",
            Self::QuickWindowDismissDownload => "quick-window-dismiss-download",
        }
    }
}

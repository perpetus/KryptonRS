/// Messages for window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowText {
    Minimize,
    Maximize,
    Restore,
    CloseWindow,
    Incognito,
}

impl WindowText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Minimize => "window-minimize",
            Self::Maximize => "window-maximize",
            Self::Restore => "window-restore",
            Self::CloseWindow => "window-close-window",
            Self::Incognito => "window-incognito",
        }
    }
}

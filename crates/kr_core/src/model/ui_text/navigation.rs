/// Messages for navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationText {
    Back,
    Forward,
    Reload,
    Stop,
    Security,
    CommandLauncher,
}

impl NavigationText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Back => "navigation-back",
            Self::Forward => "navigation-forward",
            Self::Reload => "navigation-reload",
            Self::Stop => "navigation-stop",
            Self::Security => "navigation-site-security",
            Self::CommandLauncher => "navigation-command-launcher",
        }
    }
}

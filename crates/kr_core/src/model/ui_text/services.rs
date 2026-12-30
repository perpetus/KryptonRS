/// Messages for Krypton's own services.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServicesText {
    KryptonServices,
    KryptonServicesHelp,
    Bangs,
    BangsHelp,
}

impl ServicesText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::KryptonServices => "services-use",
            Self::KryptonServicesHelp => "services-use-help",
            Self::Bangs => "services-bangs",
            Self::BangsHelp => "services-bangs-help",
        }
    }
}

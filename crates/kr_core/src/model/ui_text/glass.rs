/// Messages for glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassText {
    GlassOff,
    GlassPerformance,
    GlassQuality,
    GlassHelp,
}

impl GlassText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::GlassOff => "glass-off",
            Self::GlassPerformance => "glass-performance",
            Self::GlassQuality => "glass-quality",
            Self::GlassHelp => "glass-help",
        }
    }
}

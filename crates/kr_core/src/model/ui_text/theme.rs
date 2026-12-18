/// Messages for theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeText {
    ThemeEditor,
    ThemeCanvas,
    ThemeCanvasHint,
    ThemeSystem,
    ThemeLight,
    ThemeDark,
    ThemeAdd,
    ThemeRemove,
    ThemeHarmony,
    ThemePrevious,
    ThemeNext,
    ThemePreset,
    ThemeOpacity,
    ThemeTexture,
}

impl ThemeText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::ThemeEditor => "theme-editor",
            Self::ThemeCanvas => "theme-canvas",
            Self::ThemeCanvasHint => "theme-canvas-hint",
            Self::ThemeSystem => "theme-system",
            Self::ThemeLight => "theme-light",
            Self::ThemeDark => "theme-dark",
            Self::ThemeAdd => "theme-add",
            Self::ThemeRemove => "theme-remove",
            Self::ThemeHarmony => "theme-harmony",
            Self::ThemePrevious => "theme-previous",
            Self::ThemeNext => "theme-next",
            Self::ThemePreset => "theme-preset",
            Self::ThemeOpacity => "theme-opacity",
            Self::ThemeTexture => "theme-texture",
        }
    }
}

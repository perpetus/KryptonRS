//! The logos of the assistant's providers, with their colors on light and dark
//! surfaces. The artwork is in `assets/icons/logo-*.svg`.

/// One shape of a logo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogoShape {
    /// The file's name without `.svg`.
    pub file: &'static str,
    /// Colors as `0xRRGGBB`.
    pub light: u32,
    pub dark: u32,
}

/// A logo in one color, or in two that lie over each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderLogo {
    /// What the browser calls the provider's mark.
    pub mark: &'static str,
    pub shape: LogoShape,
    pub inside: Option<LogoShape>,
}

const fn shape(file: &'static str, light: u32, dark: u32) -> LogoShape {
    LogoShape { file, light, dark }
}

const fn logo(mark: &'static str, file: &'static str, light: u32, dark: u32) -> ProviderLogo {
    ProviderLogo {
        mark,
        shape: shape(file, light, dark),
        inside: None,
    }
}

const PROVIDER_LOGOS: [ProviderLogo; 12] = [
    logo("claude", "logo-claude", 0xD9_7757, 0xD9_7757),
    logo("openai", "logo-openai", 0x00_0000, 0xFF_FFFF),
    ProviderLogo {
        inside: Some(shape("logo-opencode-inside", 0xCF_CECD, 0x4B_4646)),
        ..logo("opencode", "logo-opencode", 0x21_1E1E, 0xF1_ECEC)
    },
    logo("gemini", "logo-gemini", 0x8E_75B2, 0xA8_92CB),
    logo("antigravity", "logo-antigravity", 0x4E_7FBE, 0x7F_AEE8),
    logo("cursor", "logo-cursor", 0x0F_0F0F, 0xF5_F5F5),
    logo("copilot", "logo-copilot", 0x0F_0F0F, 0xF5_F5F5),
    logo("kiro", "logo-kiro", 0x90_46FF, 0x90_46FF),
    logo("muse", "logo-muse", 0x00_81FB, 0x00_81FB),
    logo("pi", "logo-pi", 0x0F_0F0F, 0xF5_F5F5),
    logo("fx", "logo-fx", 0x0F_0F0F, 0xF5_F5F5),
    logo("acp", "logo-acp", 0x00_0000, 0xFF_FFFF),
];

/// The logo for a mark. None for a provider that Krypton doesn't know.
#[must_use]
pub fn provider_logo(mark: &str) -> Option<&'static ProviderLogo> {
    PROVIDER_LOGOS.iter().find(|logo| logo.mark == mark)
}

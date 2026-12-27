//! What the preview starts with, from its command line.
//!
//! `--look windows|macos|gnome|plasma`, `--dark`, `--light` and
//! `--settings [page]`, where a page is one of [`settings_page`]'s names.

use kr_core::model::{look::InterfaceLook, settings::SettingsSection};

/// The state the preview opens in.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PreviewOptions {
    pub look: InterfaceLook,
    pub dark: Option<bool>,
    pub settings: Option<SettingsSection>,
}

impl PreviewOptions {
    pub(crate) fn from_args() -> Self {
        let mut options = Self::default();
        let mut args = std::env::args().skip(1).peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--look" => {
                    options.look = match args.next().as_deref() {
                        Some("windows") => InterfaceLook::Windows,
                        Some("macos") => InterfaceLook::MacOs,
                        Some("gnome") => InterfaceLook::Gnome,
                        Some("plasma") => InterfaceLook::Plasma,
                        other => {
                            log::warn!("preview: no look named {other:?}");
                            InterfaceLook::System
                        }
                    };
                }
                "--dark" => options.dark = Some(true),
                "--light" => options.dark = Some(false),
                "--settings" => {
                    let page = args.next_if(|next| !next.starts_with("--"));
                    options.settings = Some(
                        page.as_deref()
                            .and_then(settings_page)
                            .unwrap_or(SettingsSection::Appearance),
                    );
                }
                other => log::warn!("preview: unknown option {other}"),
            }
        }
        options
    }
}

fn settings_page(name: &str) -> Option<SettingsSection> {
    Some(match name {
        "general" => SettingsSection::General,
        "appearance" => SettingsSection::Appearance,
        "privacy" => SettingsSection::Privacy,
        "search" => SettingsSection::Search,
        "downloads" => SettingsSection::Downloads,
        "languages" => SettingsSection::Languages,
        "accessibility" => SettingsSection::Accessibility,
        "about" => SettingsSection::About,
        "spaces" => SettingsSection::Workspaces,
        "shortcuts" => SettingsSection::KeyboardShortcuts,
        "links" => SettingsSection::Links,
        "containers" => SettingsSection::Containers,
        other => {
            log::warn!("preview: no Settings page named {other}");
            return None;
        }
    })
}

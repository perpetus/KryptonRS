//! What the preview starts with, from its command line.
//!
//! `--look windows|macos|gnome|plasma`, `--dark`, `--light`,
//! `--layout <names>` with commas between [`layout_flag`]'s names,
//! `--settings [page]`, where a page is one of [`settings_page`]'s names, and
//! `--open <view>`, where a view is one of [`SampleView::named`]'s names.

use kr_core::{
    core::flags::Flags,
    model::{layout::LayoutFlag, look::InterfaceLook, settings::SettingsSection},
};

use crate::sample_views::SampleView;

/// The state the preview opens in.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PreviewOptions {
    pub look: InterfaceLook,
    pub dark: Option<bool>,
    /// Added to the layout that the sample window starts in.
    pub layout: Flags<LayoutFlag>,
    pub settings: Option<SettingsSection>,
    pub open: Option<SampleView>,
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
                "--layout" => {
                    let names = args.next().unwrap_or_default();
                    for flag in names.split(',').filter_map(layout_flag) {
                        options.layout.set(flag, true);
                    }
                }
                "--settings" => {
                    let page = args.next_if(|next| !next.starts_with("--"));
                    options.settings = Some(
                        page.as_deref()
                            .and_then(settings_page)
                            .unwrap_or(SettingsSection::Appearance),
                    );
                }
                "--open" => {
                    let name = args.next().unwrap_or_default();
                    options.open = SampleView::named(&name);
                    if options.open.is_none() {
                        log::warn!("preview: no view named {name}");
                    }
                }
                other => log::warn!("preview: unknown option {other}"),
            }
        }
        options
    }
}

fn layout_flag(name: &str) -> Option<LayoutFlag> {
    Some(match name {
        "single" => LayoutFlag::ToolbarSingle,
        "collapsed" => LayoutFlag::ToolbarCollapsed,
        "right" => LayoutFlag::SidebarRight,
        "classic" => LayoutFlag::TabsClassic,
        "inline" => LayoutFlag::TabsCompact,
        "dynamic" => LayoutFlag::TabsDynamic,
        "joined" => LayoutFlag::SeamlessToolbar,
        "centered" => LayoutFlag::CenteredAddress,
        "compact" => LayoutFlag::CompactMode,
        "frameless" => LayoutFlag::FramelessMode,
        other => {
            log::warn!("preview: no layout named {other}");
            return None;
        }
    })
}

fn settings_page(name: &str) -> Option<SettingsSection> {
    Some(match name {
        "general" => SettingsSection::General,
        "appearance" => SettingsSection::Appearance,
        "plugins" => SettingsSection::Plugins,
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
        "sync" => SettingsSection::Sync,
        "ai" => SettingsSection::Assistant,
        other => {
            log::warn!("preview: no Settings page named {other}");
            return None;
        }
    })
}

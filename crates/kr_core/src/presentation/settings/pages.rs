//! Filter the Settings catalog while preserving its navigation and row order.

use crate::core::color::Color;
use crate::layout::shell_layout::min_sidebar_width;
use crate::model::{
    appearance::{AppearanceFlag, AppearancePrefs},
    browser_settings::SettingsControl,
    glass::GLASS_SUPPORTED,
    layout::{LayoutPrefs, TabLayout, tab_layout_of},
    local_models::LocalModelsState,
    settings::{LayoutChoice, SettingsSection},
    ui_text::{settings::SettingsText, tabs::TabsText},
};
use crate::presentation::settings::{
    entries::{SETTINGS_ENTRIES, SettingsEntry, SettingsEntryKind},
    layout::{LayoutOption, SETTINGS_LAYOUT_OPTIONS, layout_option_available, selected_layout},
    sections::{SETTINGS_SECTIONS, SettingsSectionItem},
    text::SettingsLabel,
};
use crate::state::{
    agent::AgentState, browser_services_state::BrowserServicesState,
    browser_settings_state::BrowserSettingsState, containers::ContainerState,
    privacy_features::PrivacyFeaturesState, settings_state::SettingsState,
    workspaces::WorkspacesState,
};

/// Browser capabilities and shell preferences that determine available rows.
pub struct SettingsSources<'a> {
    pub settings: &'a SettingsState,
    pub browser: &'a BrowserSettingsState,
    pub services: &'a BrowserServicesState,
    pub local_models: &'a LocalModelsState,
    pub layout: &'a LayoutPrefs,
    pub workspaces: &'a WorkspacesState,
    pub privacy: &'a PrivacyFeaturesState,
    pub containers: Option<&'a ContainerState>,
    pub agent: &'a AgentState,
}

/// The catalog subset available to the current browser and window.
#[derive(Debug, Default)]
pub struct SettingsPages {
    rows: Vec<&'static SettingsEntry>,
    sections: Vec<SettingsSectionItem>,
}

impl SettingsPages {
    /// Refresh when the browser's capabilities or the shell's settings change.
    pub fn rebuild(&mut self, source: &SettingsSources<'_>) {
        let containers_available = source
            .containers
            .and_then(|containers| {
                containers
                    .primary_profile
                    .and_then(|id| containers.catalog(id))
            })
            .is_some_and(|catalog| catalog.available);
        self.rows.clear();
        self.rows.extend(
            SETTINGS_ENTRIES
                .iter()
                .filter(|entry| entry_visible(entry, source, containers_available)),
        );
        self.sections.clear();
        self.sections
            .extend(SETTINGS_SECTIONS.into_iter().filter(|section| {
                let privacy = section.section == SettingsSection::Privacy
                    && !source.privacy.features().is_empty();
                let shortcuts = section.section == SettingsSection::KeyboardShortcuts
                    && source.browser.shortcuts_available;
                privacy
                    || shortcuts
                    || self
                        .rows
                        .iter()
                        .any(|entry| entry.section == section.section)
            }));
    }

    /// Visible navigation entries in the source order.
    #[must_use]
    pub fn sections(&self) -> &[SettingsSectionItem] {
        &self.sections
    }

    /// The full filtered catalog, including rows from every visible page.
    #[must_use]
    pub fn rows(&self) -> &[&'static SettingsEntry] {
        &self.rows
    }

    /// Read the current page without changing the catalog's order.
    pub fn page_rows(
        &self,
        section: SettingsSection,
    ) -> impl Iterator<Item = &'static SettingsEntry> + '_ {
        self.rows
            .iter()
            .copied()
            .filter(move |row| row.section == section)
    }
}

fn entry_visible(
    entry: &SettingsEntry,
    source: &SettingsSources<'_>,
    containers_available: bool,
) -> bool {
    match entry.kind {
        SettingsEntryKind::Control(control) => {
            source.browser.supports_control(control)
                && match control {
                    SettingsControl::DefaultBrowser => source.services.default_browser_known,
                    SettingsControl::Startup | SettingsControl::AskDownloadLocation => {
                        source.browser.editable || source.browser.managed(control)
                    }
                    SettingsControl::Search => !source.services.engines().is_empty(),
                    SettingsControl::Profile
                    | SettingsControl::DownloadLocation
                    | SettingsControl::Version
                    | SettingsControl::ReleaseNotes
                    | SettingsControl::ArchiveInactiveTabs
                    | SettingsControl::InboxPreviews
                    | SettingsControl::LegacyInterface
                    | SettingsControl::KryptonServices
                    | SettingsControl::Bangs
                    | SettingsControl::NewTabStart => true,
                }
        }
        SettingsEntryKind::Action(action) => source.browser.supports_action(action),
        SettingsEntryKind::Appearance => {
            source.settings.appearance_editable
                && (entry.label != SettingsLabel::Settings(SettingsText::InterfaceLook)
                    || source.settings.look_editable)
                && (entry.label != SettingsLabel::Settings(SettingsText::SettingsGlass)
                    || GLASS_SUPPORTED)
                && (entry.label != SettingsLabel::Settings(SettingsText::SettingsInterfaceFont)
                    || source.settings.interface_font().is_some())
                && (entry.label != SettingsLabel::Settings(SettingsText::SettingsIcons)
                    || source.settings.icon_pack_editable)
                && (entry.section != SettingsSection::BrowserIcon
                    || source
                        .settings
                        .appearance()
                        .flags
                        .has(AppearanceFlag::BrowserIconAvailable))
        }
        SettingsEntryKind::Layout => {
            source.settings.layout_editable
                && (entry.label != SettingsLabel::Tabs(TabsText::MiddleClickPinned)
                    || source.browser.sleep_available)
                && (entry.label != SettingsLabel::Tabs(TabsText::NewTabsAtTop)
                    || layout_option_available(source.layout, LayoutOption::NewTabsAtTop))
                && (entry.label != SettingsLabel::Settings(SettingsText::SettingsSidebarWidth)
                    || tab_layout_of(source.layout.flags) == TabLayout::Vertical)
                && SETTINGS_LAYOUT_OPTIONS
                    .iter()
                    .find(|(_, label)| *label == entry.label)
                    .is_none_or(|(option, _)| layout_option_available(source.layout, *option))
        }
        SettingsEntryKind::Workspaces => {
            source.settings.capabilities.workspace_editable
                || !source.workspaces.spaces().is_empty()
        }
        SettingsEntryKind::WorkspaceSwipe => {
            source.settings.layout_editable && source.settings.capabilities.workspace_switchable
        }
        SettingsEntryKind::Permissions => source.settings.capabilities.permissions_available,
        SettingsEntryKind::Containers => containers_available,
        SettingsEntryKind::Sync => source.settings.capabilities.sync_available,
        SettingsEntryKind::AssistantSwitch => source.agent.offered(),
        SettingsEntryKind::Assistant => source.agent.enabled(),
    }
}

/// Settings panel state and the layout values shown by its controls.
#[derive(Debug)]
pub struct SettingsPanel<'a> {
    pub pages: &'a SettingsPages,
    pub state: &'a SettingsState,
    pub browser: &'a BrowserSettingsState,
    pub services: &'a BrowserServicesState,
    pub local_models: &'a LocalModelsState,
    pub workspaces: &'a WorkspacesState,
    pub containers: Option<&'a ContainerState>,
    pub appearance: &'a AppearancePrefs,
    pub interface_font: Option<&'a str>,
    pub layout: &'a LayoutPrefs,
    pub selected_layout: LayoutChoice,
    pub minimum_sidebar_width: f32,
}

impl SettingsPanel<'_> {
    /// Whether the panel is currently showing the Appearance page.
    #[must_use]
    pub fn appearance_visible(&self) -> bool {
        self.state.section == SettingsSection::Appearance
    }
}

/// Read the current settings values alongside a capability-filtered page list.
pub fn present_settings<'a>(
    pages: &'a SettingsPages,
    source: &SettingsSources<'a>,
    native_titlebar: bool,
) -> SettingsPanel<'a> {
    SettingsPanel {
        pages,
        state: source.settings,
        browser: source.browser,
        services: source.services,
        local_models: source.local_models,
        workspaces: source.workspaces,
        containers: source.containers,
        appearance: source.settings.appearance(),
        interface_font: source.settings.interface_font(),
        layout: source.layout,
        selected_layout: selected_layout(source.layout),
        minimum_sidebar_width: min_sidebar_width(
            source.layout.flags,
            native_titlebar,
            source.settings.look().metrics(),
        ),
    }
}

/// Match the source's ASCII-insensitive Settings search on text resolved by the view.
#[must_use]
pub fn settings_text_matches(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

/// Keep the settings card's dark-ink threshold at the source's double precision.
#[must_use]
pub fn settings_accent_uses_dark_text(accent: Color) -> bool {
    fn linear(byte: u8) -> f64 {
        let value = f64::from(byte) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(accent.r()) + 0.7152 * linear(accent.g()) + 0.0722 * linear(accent.b()) > 0.179
}

//! Top-level Settings section order and titles.

use crate::model::{
    settings::SettingsSection,
    ui_text::{
        assistant::AssistantText, containers::ContainersText, settings::SettingsText,
        sync::SyncText,
    },
};
use crate::presentation::settings::text::{PluginText, SettingsLabel};

/// Semantic icon role for a Settings navigation entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSectionIcon {
    Settings,
    Apps,
    Archive,
    Sync,
    Link,
    Color,
    Image,
    Privacy,
    Search,
    Assistant,
    Download,
    LocalLanguage,
    Keyboard,
    Accessibility,
    Info,
}

/// One entry in the Settings navigation list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsSectionItem {
    pub section: SettingsSection,
    pub label: SettingsLabel,
    pub icon: SettingsSectionIcon,
}

const fn section(
    section: SettingsSection,
    label: SettingsText,
    icon: SettingsSectionIcon,
) -> SettingsSectionItem {
    SettingsSectionItem {
        section,
        label: SettingsLabel::Settings(label),
        icon,
    }
}

/// Navigation order from the shared Settings presenter.
pub const SETTINGS_SECTIONS: [SettingsSectionItem; 16] = {
    use SettingsSection as Section;
    use SettingsSectionIcon as Icon;
    use SettingsText as Text;
    [
        section(Section::General, Text::SettingsGeneral, Icon::Settings),
        section(Section::Workspaces, Text::SettingsWorkspaces, Icon::Apps),
        section(Section::Containers, Text::SettingsContainers, Icon::Archive),
        section(Section::Sync, Text::SettingsSync, Icon::Sync),
        section(Section::Links, Text::SettingsLinks, Icon::Link),
        section(Section::Appearance, Text::SettingsAppearance, Icon::Color),
        SettingsSectionItem {
            section: Section::Plugins,
            label: SettingsLabel::Plugins(PluginText::Title),
            icon: Icon::Apps,
        },
        section(Section::BrowserIcon, Text::SettingsBrowserIcon, Icon::Image),
        section(Section::Privacy, Text::SettingsPrivacy, Icon::Privacy),
        section(Section::Search, Text::SettingsSearch, Icon::Search),
        SettingsSectionItem {
            section: Section::Assistant,
            label: SettingsLabel::Assistant(AssistantText::Page),
            icon: Icon::Assistant,
        },
        section(Section::Downloads, Text::SettingsDownloads, Icon::Download),
        section(
            Section::Languages,
            Text::SettingsLanguages,
            Icon::LocalLanguage,
        ),
        section(
            Section::KeyboardShortcuts,
            Text::SettingsKeyboardShortcuts,
            Icon::Keyboard,
        ),
        section(
            Section::Accessibility,
            Text::SettingsAccessibility,
            Icon::Accessibility,
        ),
        section(Section::About, Text::SettingsAbout, Icon::Info),
    ]
};

/// The introductory text for the selected page.
#[must_use]
pub const fn settings_description(section: SettingsSection) -> SettingsLabel {
    use SettingsText as Text;
    SettingsLabel::Settings(match section {
        SettingsSection::General => Text::SettingsGeneralHelp,
        SettingsSection::Workspaces => Text::SettingsWorkspacesHelp,
        SettingsSection::Appearance => Text::SettingsAppearanceHelp,
        SettingsSection::Plugins => return SettingsLabel::Plugins(PluginText::Help),
        SettingsSection::BrowserIcon => Text::SettingsBrowserIconDetail,
        SettingsSection::Containers => {
            return SettingsLabel::Containers(ContainersText::ContainerSettingsDescription);
        }
        SettingsSection::Sync => return SettingsLabel::Sync(SyncText::Help),
        SettingsSection::Assistant => {
            return SettingsLabel::Assistant(AssistantText::PageHelp);
        }
        SettingsSection::Privacy => Text::SettingsPrivacyHelp,
        SettingsSection::Search => Text::SettingsSearchHelp,
        SettingsSection::Downloads => Text::SettingsDownloadsHelp,
        SettingsSection::Languages => Text::SettingsLanguagesHelp,
        SettingsSection::Links => Text::SettingsEmpty,
        SettingsSection::KeyboardShortcuts => Text::SettingsKeyboardShortcutsHelp,
        SettingsSection::Accessibility => Text::SettingsAccessibilityHelp,
        SettingsSection::About => Text::SettingsAboutHelp,
    })
}

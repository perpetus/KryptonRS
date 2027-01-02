//! Settings labels reuse their existing area-specific catalog entries.

use crate::model::ui_text::{
    assistant::AssistantText, containers::ContainersText, glass::GlassText, layout::LayoutText,
    services::ServicesText, settings::SettingsText, sync::SyncText, tabs::TabsText,
};

/// A label sourced from the Settings catalog or the feature it controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsLabel {
    Settings(SettingsText),
    Assistant(AssistantText),
    Containers(ContainersText),
    Glass(GlassText),
    Layout(LayoutText),
    Plugins(PluginText),
    Services(ServicesText),
    Sync(SyncText),
    Tabs(TabsText),
}

/// Built-in plugin settings labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginText {
    Title,
    Help,
}

impl SettingsLabel {
    /// Stable message identifier for render-time resolution.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Settings(text) => text.fluent_id(),
            Self::Assistant(text) => text.fluent_id(),
            Self::Containers(text) => text.fluent_id(),
            Self::Glass(text) => text.fluent_id(),
            Self::Layout(text) => text.fluent_id(),
            Self::Plugins(PluginText::Title) => "plugins-title",
            Self::Plugins(PluginText::Help) => "plugins-page-help",
            Self::Services(text) => text.fluent_id(),
            Self::Sync(text) => text.fluent_id(),
            Self::Tabs(text) => text.fluent_id(),
        }
    }
}

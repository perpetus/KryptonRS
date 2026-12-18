//! Settings labels reuse their existing area-specific catalog entries.

use crate::model::ui_text::{
    containers::ContainersText, layout::LayoutText, settings::SettingsText, tabs::TabsText,
};

/// A label sourced from the Settings catalog or the feature it controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsLabel {
    Settings(SettingsText),
    Containers(ContainersText<'static>),
    Layout(LayoutText),
    Tabs(TabsText),
}

impl SettingsLabel {
    /// Stable message identifier for render-time resolution.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Settings(text) => text.fluent_id(),
            Self::Containers(text) => text.fluent_id(),
            Self::Layout(text) => text.fluent_id(),
            Self::Tabs(text) => text.fluent_id(),
        }
    }
}

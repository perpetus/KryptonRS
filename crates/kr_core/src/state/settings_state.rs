use crate::core::result::{Error, ErrorCode, Result};
use crate::model::{
    appearance::{AppearanceFlag, AppearancePrefs},
    glass::GlassMode,
    settings::SettingsSection,
};

/// Which browser settings features can be edited in this window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsCapabilities {
    pub workspace_editable: bool,
    pub workspace_switchable: bool,
    pub search_editable: bool,
    pub default_editable: bool,
    /// The browser has a Site settings page to open.
    pub permissions_available: bool,
}

/// Changes that the appearance snapshot can cause in dependent views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppearanceChange {
    pub settings: bool,
    pub theme: bool,
    pub tab_preview: bool,
    /// Layout, tabs and Library share the affected chrome appearance values.
    pub layout: bool,
}

/// Settings navigation and the browser's effective appearance preferences.
#[derive(Debug, Default)]
pub struct SettingsState {
    appearance: AppearancePrefs,
    interface_font: Option<String>,
    pub open: bool,
    pub navigation_collapsed: bool,
    pub section: SettingsSection,
    pub open_serial: u32,
    pub appearance_editable: bool,
    pub layout_editable: bool,
    pub icon_pack_editable: bool,
    pub capabilities: SettingsCapabilities,
}

impl SettingsState {
    /// Appearance as currently applied to the window.
    #[must_use]
    pub const fn appearance(&self) -> &AppearancePrefs {
        &self.appearance
    }

    /// Browser-selected interface font, if set.
    #[must_use]
    pub fn interface_font(&self) -> Option<&str> {
        self.interface_font.as_deref()
    }

    /// Validates appearance and reports the dependent outputs that changed.
    pub fn set_appearance(
        &mut self,
        mut prefs: AppearancePrefs,
        icon_pack_editable: bool,
        interface_font: Option<&str>,
    ) -> Result<AppearanceChange> {
        if prefs.flags.has(AppearanceFlag::MinimalMenus)
            && prefs.flags.has(AppearanceFlag::NormalMenus)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Conflicting menu density flags",
            ));
        }
        // The baseline keeps the feature off in its effective appearance.
        prefs.glass_mode = GlassMode::Off;
        let mut change = AppearanceChange::default();
        if prefs != self.appearance {
            change.layout = prefs.flags.has(AppearanceFlag::HideShadows)
                != self.appearance.flags.has(AppearanceFlag::HideShadows)
                || prefs.customization.corners != self.appearance.customization.corners
                || prefs.customization.rows != self.appearance.customization.rows;
            self.appearance = prefs;
            change.settings = true;
            change.theme = true;
            change.tab_preview = true;
        }
        if self.interface_font() != interface_font {
            self.interface_font = interface_font.map(str::to_owned);
            change.settings = true;
        }
        if self.icon_pack_editable != icon_pack_editable {
            self.icon_pack_editable = icon_pack_editable;
            change.settings = true;
        }
        Ok(change)
    }

    /// Opens the panel with the permissions available to this interaction.
    pub fn open(
        &mut self,
        section: SettingsSection,
        appearance_editable: bool,
        layout_editable: bool,
    ) {
        self.open = true;
        self.section = section;
        self.appearance_editable = appearance_editable;
        self.icon_pack_editable &= appearance_editable;
        self.layout_editable = layout_editable;
        self.open_serial = self.open_serial.wrapping_add(1);
    }

    /// Applies a browser capability update.
    pub fn set_capabilities(&mut self, capabilities: SettingsCapabilities) {
        self.capabilities = capabilities;
    }

    /// Closes settings and reports a change to visibility.
    pub fn close(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    /// Selects a settings page.
    pub fn select_section(&mut self, section: SettingsSection) -> bool {
        let changed = self.section != section;
        self.section = section;
        changed
    }

    /// Changes whether section navigation occupies its full width.
    pub fn set_navigation_collapsed(&mut self, collapsed: bool) {
        self.navigation_collapsed = collapsed;
    }
}

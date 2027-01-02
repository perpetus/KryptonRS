use std::num::NonZeroU64;

use crate::{
    core::{
        color::Color,
        ids::{SpaceId, TabId},
        result::Result,
    },
    model::{
        appearance::{AppearanceFlag, AppearancePrefs},
        layout::{TabLayout, tab_layout_of},
        look::{InterfaceLook, ResolvedLook},
        settings::SettingsSection,
        space::{ProfileChoice, Space, SpaceProfile},
        space_creation::{PendingSpaceDraft, SpaceCreationState},
        window::WindowFlag,
        workspace_theme::WorkspaceTheme,
    },
    state::{
        store::{Changes, Dirty, MenuUpdate, Store, change},
        theme_editor_state::ThemeChange,
    },
};

/// Everything that is measured or coloured by the look.
fn look_changes(changed: bool) -> Changes {
    change(Dirty::Settings, changed)
        | change(Dirty::Theme, changed)
        | change(Dirty::TabPreview, changed)
        | change(Dirty::Layout, changed)
        | change(Dirty::Tabs, changed)
        | change(Dirty::Library, changed)
}

impl Store {
    /// Uses the inline creation form only in a normal vertical-tab window.
    #[must_use]
    pub fn use_sidebar_space_creation(&self, space: Option<SpaceId>) -> bool {
        let window = &self.window.window;
        space.is_none()
            && tab_layout_of(self.window.prefs().flags) == TabLayout::Vertical
            && !window.client.is_empty()
            && !window.flags.has(WindowFlag::Quick)
            && !window.flags.has(WindowFlag::Fullscreen)
            && !window.flags.has(WindowFlag::TabFullscreen)
    }

    /// Applies the browser's workspace catalog and current workspace.
    #[must_use]
    pub fn set_spaces(&mut self, spaces: Vec<Space>, active: Option<SpaceId>) -> Changes {
        if self.workspaces.spaces() == spaces && self.workspaces.active() == active {
            return Changes::EMPTY;
        }
        self.workspaces.set_spaces(spaces, active);
        Changes::from(Dirty::Spaces) | Dirty::Tabs.into() | Dirty::Theme.into()
    }

    /// Applies the browser's available profiles and space-to-profile mapping.
    #[must_use]
    pub fn set_space_profiles(
        &mut self,
        choices: Vec<ProfileChoice>,
        profiles: Vec<SpaceProfile>,
    ) -> Changes {
        self.workspaces.set_profiles(choices, profiles);
        Changes::from(Dirty::Spaces) | Dirty::WorkspaceEditor.into()
    }

    /// Opens the workspace editor, tab icon editor, or inline sidebar space
    /// creation drawer, retiring any open menu and dismissing address state.
    #[must_use]
    pub fn open_workspace_editor(
        &mut self,
        value: Space,
        can_remove: bool,
        icon_tab: Option<TabId>,
        sidebar_creation: Option<SpaceCreationState>,
    ) -> MenuUpdate {
        let closed = self.menus.retire();
        let dismissed = self.close_address() | self.dismiss_preview() | self.dismiss_switcher();
        let layout_changed =
            self.workspace_editor
                .open(value, can_remove, icon_tab, sidebar_creation);
        MenuUpdate {
            changes: dismissed
                | Dirty::WorkspaceEditor.into()
                | change(Dirty::Layout, layout_changed),
            closed,
            ..MenuUpdate::default()
        }
    }

    /// Closes an open workspace editor, tab icon editor, or sidebar creation drawer.
    #[must_use]
    pub fn close_workspace_editor(&mut self) -> Changes {
        if !self.workspace_editor.open {
            return Changes::EMPTY;
        }
        let layout_changed = self.workspace_editor.close();
        Changes::from(Dirty::WorkspaceEditor) | change(Dirty::Layout, layout_changed)
    }

    /// Updates the draft accent colour while inline sidebar space creation is active.
    #[must_use]
    pub fn set_space_creation_accent(&mut self, accent: Color) -> Changes {
        let changed = self
            .workspace_editor
            .set_space_creation_accent(accent.with_alpha(255));
        change(Dirty::WorkspaceEditor, changed)
    }

    /// Records an in-flight sidebar space creation draft request.
    pub const fn set_pending_space_draft(&mut self, draft: Option<PendingSpaceDraft>) {
        self.workspace_editor.pending_space_draft = draft;
    }

    /// Clears eligibility on an in-flight draft request so completion discards it.
    pub const fn cancel_pending_space_draft(&mut self) {
        if let Some(pending) = self.workspace_editor.pending_space_draft.as_mut() {
            pending.interaction = None;
        }
    }

    /// Claims a matching pending space draft once the host reports readiness.
    pub fn take_pending_space_draft(&mut self, request: NonZeroU64) -> Option<PendingSpaceDraft> {
        let pending = self.workspace_editor.pending_space_draft?;
        if pending.request != request {
            return None;
        }
        self.workspace_editor.pending_space_draft = None;
        Some(pending)
    }

    /// Publishes one workspace theme.
    pub fn set_workspace_theme(
        &mut self,
        space: Option<SpaceId>,
        theme: WorkspaceTheme,
    ) -> Result<Changes> {
        let update = self
            .themes
            .set_theme(space.or_else(|| self.workspaces.active()), theme)?;
        Ok(match update {
            ThemeChange::Unchanged => Changes::EMPTY,
            ThemeChange::Editor => Dirty::ThemeEditor.into(),
            ThemeChange::Window => Dirty::Theme.into(),
            ThemeChange::WindowAndEditor => Changes::from(Dirty::Theme) | Dirty::ThemeEditor.into(),
        })
    }

    /// Applies the browser's effective appearance choices and optional font.
    pub fn set_appearance(
        &mut self,
        prefs: AppearancePrefs,
        icon_pack_editable: bool,
        font: Option<&str>,
    ) -> Result<Changes> {
        let markers = self
            .settings
            .appearance()
            .flags
            .has(AppearanceFlag::HideDefaultContainerMarkers)
            != prefs.flags.has(AppearanceFlag::HideDefaultContainerMarkers);
        let update = self
            .settings
            .set_appearance(prefs, icon_pack_editable, font)?;
        if markers {
            self.containers.invalidate_markers();
        }
        let section_changed = self.settings.section == SettingsSection::BrowserIcon
            && !prefs.flags.has(AppearanceFlag::BrowserIconAvailable)
            && self.settings.select_section(SettingsSection::Appearance);
        Ok(change(Dirty::Settings, update.settings || section_changed)
            | change(Dirty::Theme, update.theme)
            | change(Dirty::TabPreview, update.tab_preview)
            | change(Dirty::Layout, update.layout)
            | change(Dirty::Tabs, update.layout)
            | change(Dirty::Library, update.layout)
            | change(Dirty::Containers, markers))
    }

    /// Applies the profile's stored look and the themes stored with it.
    #[must_use]
    pub fn set_interface_theme(&mut self, look: InterfaceLook, themes: &str) -> Changes {
        self.settings.set_interface_themes(themes);
        self.set_look_choice(look)
    }

    /// Applies the look the profile chose.
    #[must_use]
    pub fn set_look_choice(&mut self, look: InterfaceLook) -> Changes {
        let changed = self.settings.set_look_choice(look);
        look_changes(changed)
    }

    /// Applies a reversible plugin look to the current window.
    #[must_use]
    pub fn set_plugin_look(&mut self, look: Option<InterfaceLook>) -> Changes {
        look_changes(self.settings.set_plugin_look(look))
    }

    /// Records the desktop's own look, which the platform reports once.
    #[must_use]
    pub fn set_system_look(&mut self, look: ResolvedLook) -> Changes {
        let changed = self.settings.set_system_look(look);
        look_changes(changed)
    }
}

use crate::core::{
    color::Color,
    ids::{SpaceId, TabId},
};
use crate::model::{
    space::{ProfileChoice, Space, SpaceProfile},
    space_creation::SpaceCreationState,
    workspace_editor::WorkspaceEditorState,
    workspace_symbols::DEFAULT_WORKSPACE_SYMBOL,
};

/// Browser-provided workspaces and profile metadata.
#[derive(Debug, Default)]
pub struct WorkspacesState {
    spaces: Vec<Space>,
    active: Option<SpaceId>,
    profile_choices: Vec<ProfileChoice>,
    profiles: Vec<SpaceProfile>,
}

impl WorkspacesState {
    /// Changes the workspace order and active workspace in one browser update.
    pub fn set_spaces(&mut self, mut spaces: Vec<Space>, active: Option<SpaceId>) {
        for space in &mut spaces {
            if space.glyph.is_empty() {
                space.glyph.push_str(DEFAULT_WORKSPACE_SYMBOL);
            }
        }
        self.spaces = spaces;
        self.active = active;
    }

    /// Sets both sides of the profile choices for current workspaces.
    pub fn set_profiles(&mut self, choices: Vec<ProfileChoice>, profiles: Vec<SpaceProfile>) {
        self.profile_choices = choices;
        self.profiles = profiles;
    }

    /// Workspace order published by the browser.
    #[must_use]
    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    /// The current workspace, if the browser names one.
    #[must_use]
    pub const fn active(&self) -> Option<SpaceId> {
        self.active
    }

    /// The browser's available profiles.
    #[must_use]
    pub fn profile_choices(&self) -> &[ProfileChoice] {
        &self.profile_choices
    }

    /// All workspace profile associations.
    #[must_use]
    pub fn profiles(&self) -> &[SpaceProfile] {
        &self.profiles
    }

    /// Finds a workspace by ID.
    #[must_use]
    pub fn find(&self, space: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|item| item.id == Some(space))
    }

    /// Finds the profile association for a workspace.
    #[must_use]
    pub fn find_profile(&self, space: SpaceId) -> Option<&SpaceProfile> {
        self.profiles.iter().find(|profile| profile.space == space)
    }
}

impl WorkspaceEditorState {
    /// Opens the editor. Returns whether its sidebar layout needs refreshing.
    pub fn open(
        &mut self,
        value: Space,
        can_remove: bool,
        icon_tab: Option<TabId>,
        sidebar_creation: Option<SpaceCreationState>,
    ) -> bool {
        let layout_changed = self.sidebar_creation.is_some() || sidebar_creation.is_some();
        self.sidebar_creation = sidebar_creation;
        self.value = value;
        self.icon_tab = icon_tab;
        self.can_remove = can_remove;
        self.open = true;
        self.serial = self.serial.wrapping_add(1);
        layout_changed
    }

    /// Closes the editor. Returns whether its sidebar layout needs refreshing.
    pub fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.sidebar_creation.take().is_some()
    }

    /// Closes an open editor when its icon source tab is removed.
    pub fn forget_tab(&mut self, id: TabId) -> bool {
        self.icon_tab == Some(id) && self.close()
    }

    /// Applies the workspace creation surface's selected accent.
    pub fn set_space_creation_accent(&mut self, accent: Color) -> bool {
        if self.sidebar_creation.is_none() || self.value.color == accent {
            return false;
        }
        self.value.color = accent;
        true
    }
}

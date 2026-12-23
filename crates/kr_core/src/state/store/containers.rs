use crate::{
    core::{
        ids::{ProfileId, SpaceId, TabId},
        result::{Error, ErrorCode, Result},
    },
    model::{
        containers::{Container, ContainerCatalog, ContainerEdit},
        settings::SettingsSection,
        space::SpaceProfileStatus,
    },
    state::store::{Changes, Dirty, Store, change},
};

impl Store {
    /// The profile whose containers `space` uses. A Space without its own
    /// profile uses the window's.
    #[must_use]
    pub fn container_profile(&self, space: Option<SpaceId>) -> Option<ProfileId> {
        if let Some(profile) = space.and_then(|space| self.workspaces.find_profile(space)) {
            return profile
                .profile
                .filter(|_| profile.status == SpaceProfileStatus::Ready);
        }
        self.workspaces
            .profile_choices()
            .iter()
            .find(|choice| choice.current)
            .map_or(self.containers.primary_profile, |choice| Some(choice.id))
    }

    /// Replaces a profile's container catalog (`containers_controller.cpp:61-86`).
    pub fn set_container_catalog(
        &mut self,
        profile: ProfileId,
        catalog: ContainerCatalog,
    ) -> Result<Changes> {
        if !catalog.available && !catalog.entries.is_empty() {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid container catalog",
            ));
        }
        self.containers.set_catalog(profile, catalog)?;
        let reset_settings = self.settings.section == SettingsSection::Containers
            && !self
                .containers
                .primary_profile
                .and_then(|id| self.containers.catalog(id))
                .is_some_and(|item| item.available)
            && self.settings.select_section(SettingsSection::Workspaces);
        Ok(Changes::from(Dirty::Containers)
            | Dirty::Tabs.into()
            | Dirty::WorkspaceEditor.into()
            | change(Dirty::Settings, reset_settings))
    }

    /// Applies one incremental browser edit to a profile's container catalog.
    pub fn edit_container_catalog(
        &mut self,
        profile: ProfileId,
        edit: ContainerEdit,
        value: Container,
        index: usize,
    ) -> Result<Changes> {
        self.containers.edit_catalog(profile, edit, value, index)?;
        Ok(Changes::from(Dirty::Containers) | Dirty::Tabs.into() | Dirty::WorkspaceEditor.into())
    }

    /// Binds a tab to a container ID (or clears it when `id` is empty).
    #[must_use]
    pub fn bind_tab_container(&mut self, tab: TabId, profile: ProfileId, id: String) -> Changes {
        self.containers.bind_tab(tab, profile, id);
        Changes::from(Dirty::Containers) | Dirty::Tabs.into()
    }

    /// Updates a workspace's default container for `profile`.
    #[must_use]
    pub fn set_space_default_container(
        &mut self,
        space: SpaceId,
        profile: ProfileId,
        id: String,
    ) -> Changes {
        self.containers.set_default(space, profile, id);
        Changes::from(Dirty::Containers) | Dirty::Tabs.into() | Dirty::WorkspaceEditor.into()
    }

    /// Stores a runtime container descriptor for a tab outside the profile catalog.
    #[must_use]
    pub fn upsert_runtime_container(&mut self, profile: ProfileId, value: Container) -> Changes {
        self.containers.upsert_runtime(profile, value);
        Changes::from(Dirty::Containers) | Dirty::Tabs.into()
    }
}

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::core::{
    color::Color,
    ids::{ProfileId, SpaceId, TabId},
    result::{Error, ErrorCode, Result},
};
use crate::model::containers::{
    Container, ContainerCatalog, ContainerEdit, ContainerIcon, ContainerKey,
};

/// Browser catalogs and the reverse index used to invalidate tab markers.
#[derive(Debug, Default)]
pub struct ContainerState {
    catalogs: HashMap<ProfileId, ContainerCatalog>,
    runtime: BTreeMap<ContainerKey, Container>,
    users: BTreeMap<ContainerKey, HashSet<TabId>>,
    bindings: HashMap<TabId, ContainerKey>,
    defaults: HashMap<SpaceId, ContainerKey>,
    changed_tabs: HashSet<TabId>,
    pub primary_profile: Option<ProfileId>,
}

impl ContainerState {
    /// The last catalog published by the profile.
    #[must_use]
    pub fn catalog(&self, profile: ProfileId) -> Option<&ContainerCatalog> {
        self.catalogs.get(&profile)
    }

    /// Looks up an entry of an available catalog.
    #[must_use]
    pub fn find(&self, profile: ProfileId, id: &str) -> Option<&Container> {
        self.catalog(profile)
            .filter(|catalog| catalog.available)?
            .entries
            .iter()
            .find(|entry| entry.id == id)
    }

    /// Applies a catalog after validating all identifiers.
    pub fn set_catalog(&mut self, profile: ProfileId, catalog: ContainerCatalog) -> Result {
        let mut ids = HashSet::with_capacity(catalog.entries.len());
        for entry in &catalog.entries {
            if entry.id.is_empty() || !ids.insert(entry.id.as_str()) {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Invalid container catalog id",
                ));
            }
        }

        let previous = self.catalogs.get(&profile);
        if let Some(previous) = previous {
            for entry in &previous.entries {
                if !ids.contains(entry.id.as_str()) {
                    let key = ContainerKey {
                        profile,
                        id: entry.id.clone(),
                    };
                    if self.users.contains_key(&key) {
                        self.runtime.insert(key.clone(), entry.clone());
                    }
                    invalidate_users(&self.users, &mut self.changed_tabs, &key);
                    self.defaults.retain(|_, value| *value != key);
                }
            }
        }
        for entry in &catalog.entries {
            let old = previous
                .filter(|catalog| catalog.available)
                .and_then(|catalog| catalog.entries.iter().find(|item| item.id == entry.id));
            let key = ContainerKey {
                profile,
                id: entry.id.clone(),
            };
            if old != Some(entry) {
                invalidate_users(&self.users, &mut self.changed_tabs, &key);
            }
            self.runtime.remove(&key);
        }
        self.catalogs.insert(profile, catalog);
        self.primary_profile.get_or_insert(profile);
        Ok(())
    }

    /// Applies an incremental browser catalog edit.
    #[expect(
        clippy::indexing_slicing,
        reason = "Indices are resolved inside the managed suffix before the edit"
    )]
    pub fn edit_catalog(
        &mut self,
        profile: ProfileId,
        edit: ContainerEdit,
        value: Container,
        index: usize,
    ) -> Result {
        let entries = &mut self
            .catalogs
            .get_mut(&profile)
            .filter(|catalog| catalog.available && !value.id.is_empty())
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidArgument,
                    "Container catalog is unavailable",
                )
            })?
            .entries;
        let existing = entries.iter().position(|item| item.id == value.id);
        let key = ContainerKey {
            profile,
            id: value.id.clone(),
        };
        if edit == ContainerEdit::Create {
            if existing.is_some() || index > entries.len() {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Invalid container insertion",
                ));
            }
            entries.insert(index, value);
            self.runtime.remove(&key);
            self.invalidate(&key);
            return Ok(());
        }

        let from = existing.ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown container"))?;
        match edit {
            ContainerEdit::Update => {
                if entries[from] != value {
                    entries[from] = value;
                    self.invalidate(&key);
                }
            }
            ContainerEdit::Remove => {
                let old = entries.remove(from);
                if self.users.contains_key(&key) {
                    self.runtime.insert(key.clone(), old);
                }
                self.invalidate(&key);
                self.defaults.retain(|_, value| *value != key);
            }
            ContainerEdit::Move => {
                if index >= entries.len() {
                    return Err(Error::new(
                        ErrorCode::InvalidArgument,
                        "Invalid container destination",
                    ));
                }
                if from < index {
                    entries[from..=index].rotate_left(1);
                } else {
                    entries[index..=from].rotate_right(1);
                }
            }
            ContainerEdit::Create => {}
        }
        Ok(())
    }

    /// Retains runtime identity when an available catalog does not supply it.
    pub fn upsert_runtime(&mut self, profile: ProfileId, value: Container) {
        if self.find(profile, &value.id).is_some() {
            return;
        }
        let key = ContainerKey {
            profile,
            id: value.id.clone(),
        };
        self.invalidate(&key);
        self.runtime.insert(key, value);
    }

    /// Binds a tab to storage, with an empty ID clearing the binding.
    pub fn bind_tab(&mut self, tab: TabId, profile: ProfileId, id: String) {
        let key = ContainerKey { profile, id };
        if self.bindings.get(&tab) == Some(&key) {
            return;
        }
        self.forget_tab(tab);
        if !key.id.is_empty() {
            self.users.entry(key.clone()).or_default().insert(tab);
            self.bindings.insert(tab, key);
        }
        self.changed_tabs.insert(tab);
    }

    /// The storage container a tab is bound to.
    #[must_use]
    pub fn tab_binding(&self, tab: TabId) -> Option<&ContainerKey> {
        self.bindings.get(&tab)
    }

    /// Releases the tab and any removed catalog entry it kept alive.
    pub fn forget_tab(&mut self, tab: TabId) {
        let Some(key) = self.bindings.remove(&tab) else {
            return;
        };
        if let Some(users) = self.users.get_mut(&key) {
            users.remove(&tab);
            if users.is_empty() {
                self.users.remove(&key);
                self.runtime.remove(&key);
            }
        }
        self.changed_tabs.remove(&tab);
    }

    /// Sets a workspace default, with an empty ID clearing it.
    pub fn set_default(&mut self, space: SpaceId, profile: ProfileId, id: String) {
        self.forget_default(space);
        if !id.is_empty() {
            let key = ContainerKey { profile, id };
            self.invalidate(&key);
            self.defaults.insert(space, key);
        }
    }

    /// Clears the default and invalidates the old marker set.
    pub fn forget_default(&mut self, space: SpaceId) {
        if let Some(key) = self.defaults.remove(&space) {
            self.invalidate(&key);
        }
    }

    /// The active default must still exist in the profile catalog.
    #[must_use]
    pub fn default_id(&self, space: SpaceId, profile: ProfileId) -> Option<&str> {
        let key = self.defaults.get(&space)?;
        (key.profile == profile && self.find(profile, &key.id).is_some()).then_some(key.id.as_str())
    }

    /// The container a tab is open in, from the catalog or its retained identity.
    #[must_use]
    pub fn tab_container(&self, tab: TabId) -> Option<&Container> {
        let key = self.bindings.get(&tab)?;
        self.find(key.profile, &key.id)
            .or_else(|| self.runtime.get(key))
    }

    /// Resolves one marker from catalog data or a retained runtime identity.
    #[must_use]
    pub fn marker(&self, tab: TabId, space: Option<SpaceId>, hide_default: bool) -> Color {
        let Some(key) = self.bindings.get(&tab) else {
            return Color::default();
        };
        if hide_default
            && space.and_then(|space| self.default_id(space, key.profile)) == Some(&key.id)
        {
            return Color::default();
        }
        self.tab_container(tab)
            .map_or_else(Color::default, |entry| entry.color)
    }

    /// Invalidates the markers after a window-wide preference change.
    pub fn invalidate_markers(&mut self) {
        self.changed_tabs.extend(self.bindings.keys().copied());
    }

    /// Invalidates a tab if it has a binding.
    pub fn invalidate_tab(&mut self, tab: TabId) {
        if self.bindings.contains_key(&tab) {
            self.changed_tabs.insert(tab);
        }
    }

    /// Returns the IDs whose markers the view should refresh.
    #[must_use]
    pub const fn changed_tabs(&self) -> &HashSet<TabId> {
        &self.changed_tabs
    }

    /// Resets notifications while preserving their storage.
    pub fn clear_changes(&mut self) {
        self.changed_tabs.clear();
    }

    fn invalidate(&mut self, key: &ContainerKey) {
        invalidate_users(&self.users, &mut self.changed_tabs, key);
    }
}

fn invalidate_users(
    users: &BTreeMap<ContainerKey, HashSet<TabId>>,
    changed: &mut HashSet<TabId>,
    key: &ContainerKey,
) {
    if let Some(tabs) = users.get(key) {
        changed.extend(tabs.iter().copied());
    }
}

/// The persisted icon glyph for a known container role.
#[must_use]
pub const fn container_glyph(icon: ContainerIcon) -> &'static str {
    match icon {
        ContainerIcon::Personal => "\u{E77B}",
        ContainerIcon::Work => "\u{E821}",
        ContainerIcon::Shopping => "\u{E7BF}",
        ContainerIcon::Social => "\u{E716}",
        ContainerIcon::Events => "\u{E787}",
        ContainerIcon::Banking => "\u{E8D7}",
        ContainerIcon::Star => "\u{E734}",
        ContainerIcon::Travel => "\u{E709}",
        ContainerIcon::School => "\u{E7BE}",
        ContainerIcon::Private => "\u{E72E}",
        ContainerIcon::Messaging => "\u{E8BD}",
    }
}

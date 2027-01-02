//! Validated plugins and the persisted grant for each installed ID.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use kr_core::plugin::manifest::{Manifest, PERMISSIONS, Permission, Problem};

/// Which installation path owns an ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Folder,
    Ai,
}

pub(crate) type Assets = BTreeMap<String, Arc<gpui::RenderImage>>;

/// Validated asset payloads stay owned by the plugin.
pub(crate) struct Plugin {
    pub manifest: Manifest,
    pub assets: Assets,
    pub source: Source,
    pub json: String,
    pub original_assets: Vec<super::DraftAsset>,
}

/// A broken local folder is represented in Settings independently of healthy plugins.
pub(crate) struct Fault {
    pub name: String,
    pub problems: Vec<Problem>,
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub plugins: BTreeMap<String, Arc<Plugin>>,
    pub faults: Vec<Fault>,
    pub conflicts: BTreeSet<String>,
}

#[derive(Clone, Default)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub selected_look: Option<String>,
    pub paused: BTreeSet<String>,
    pub grants: BTreeMap<String, BTreeSet<String>>,
}

impl Preferences {
    pub fn allows(&self, plugin: &Plugin) -> bool {
        self.enabled
            && !self.paused.contains(&plugin.manifest.id)
            && plugin.manifest.entry.is_none()
            && self.grants.contains_key(&plugin.manifest.id)
    }

    pub fn set(&mut self, plugin: &Plugin, enabled: bool) {
        if enabled && plugin.manifest.entry.is_none() {
            self.paused.remove(&plugin.manifest.id);
            self.grants
                .insert(plugin.manifest.id.clone(), grant_for(plugin));
        } else {
            self.paused.insert(plugin.manifest.id.clone());
        }
    }

    pub fn reconcile(&mut self, catalog: &Catalog) -> bool {
        let mut changed = false;
        self.grants.retain(|id, grant| {
            let Some(plugin) = catalog.plugins.get(id) else {
                changed = true;
                return false;
            };
            let current = grant_for(plugin);
            if plugin.manifest.entry.is_some() || !current.is_subset(grant) {
                changed = true;
                return false;
            }
            changed |= *grant != current;
            *grant = current;
            true
        });
        let paused = self.paused.len();
        self.paused.retain(|id| self.grants.contains_key(id));
        changed || self.paused.len() != paused
    }
}

fn source_key(source: Source) -> &'static str {
    match source {
        Source::Folder => "source:folder",
        Source::Ai => "source:ai",
    }
}

fn grant_for(plugin: &Plugin) -> BTreeSet<String> {
    plugin
        .manifest
        .permissions
        .iter()
        .copied()
        .map(permission_key)
        .chain(
            plugin
                .manifest
                .command_names()
                .into_iter()
                .map(|command| format!("action:{command}")),
        )
        .chain(std::iter::once(source_key(plugin.source).to_owned()))
        .collect()
}

fn permission_key(permission: Permission) -> String {
    match permission {
        Permission::Hook(command) => format!("hook:{command}"),
        Permission::Slots
        | Permission::Override
        | Permission::ReadTabs
        | Permission::RunCommands
        | Permission::Observe
        | Permission::Look => PERMISSIONS
            .iter()
            .find_map(|(key, item)| (*item == permission).then_some((*key).to_owned()))
            .unwrap_or_default(),
    }
}

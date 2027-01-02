//! Shared profile catalogue, consent and recovery state.

mod drafts;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{App, AppContext as _, AsyncApp, Context, Entity, Global};

use super::{
    catalog::{Catalog, Plugin, Preferences},
    files,
};

pub(crate) use drafts::Review;

#[derive(Default)]
struct Profiles {
    instances: BTreeMap<PathBuf, Entity<Profile>>,
    safe_mode: bool,
}

impl Global for Profiles {}

pub(crate) struct Profile {
    pub folder: PathBuf,
    pub catalog: Catalog,
    pub prefs: Preferences,
    pub recovering: bool,
    pub loading: bool,
    pub failed: bool,
    pub review: Option<Review>,
    pub pending_draft: bool,
    writes: Arc<Mutex<u64>>,
    revision: u64,
    generation: u64,
}

impl Profile {
    pub fn for_folder(folder: PathBuf, cx: &mut App) -> Entity<Self> {
        if let Some(profile) = cx.default_global::<Profiles>().instances.get(&folder) {
            return profile.clone();
        }
        super::register_input(cx);
        let keep_disabled = cx.global::<Profiles>().safe_mode;
        let profile = cx.new(|cx| {
            let mut profile = Self {
                folder: folder.clone(),
                catalog: Catalog::default(),
                prefs: Preferences::default(),
                recovering: keep_disabled,
                loading: false,
                failed: false,
                review: None,
                pending_draft: false,
                writes: Arc::default(),
                revision: 0,
                generation: 0,
            };
            profile.reload(cx);
            profile
        });
        cx.global_mut::<Profiles>()
            .instances
            .insert(folder.clone(), profile.clone());
        cx.on_app_quit(move |cx| {
            cx.background_executor().spawn({
                let folder = folder.clone();
                async move {
                    files::clean_launch(&folder);
                }
            })
        })
        .detach();
        profile
    }

    pub fn active(&self) -> impl Iterator<Item = &Arc<Plugin>> {
        let trial = self
            .review
            .as_ref()
            .filter(|review| review.trial)
            .map(|review| &review.plugin);
        self.catalog
            .plugins
            .values()
            .filter(move |plugin| {
                !self.recovering
                    && trial.is_none_or(|trial| trial.manifest.id != plugin.manifest.id)
                    && self.prefs.allows(plugin)
            })
            .chain(trial.filter(|_| !self.recovering))
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.loading || self.review.is_some() {
            return;
        }
        self.prefs.enabled = enabled;
        if !enabled {
            self.prefs.selected_look = None;
        }
        if enabled {
            self.recovering = false;
            cx.global_mut::<Profiles>().safe_mode = false;
        }
        self.save(cx);
        cx.notify();
    }

    pub fn set_plugin(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        if self.loading || self.review.is_some() {
            return;
        }
        if let Some(plugin) = self.catalog.plugins.get(id) {
            self.prefs.set(plugin, enabled);
            if !enabled && self.prefs.selected_look.as_deref() == Some(id) {
                self.prefs.selected_look = None;
            }
            self.save(cx);
            cx.notify();
        }
    }

    pub fn trial(&self) -> Option<&Arc<Plugin>> {
        self.review
            .as_ref()
            .filter(|review| review.trial && !self.recovering)
            .map(|review| &review.plugin)
    }

    pub fn selected_look(&self) -> Option<kr_core::plugin::manifest::LookStyle> {
        if self.recovering {
            return None;
        }
        if let Some(look) = self
            .trial()
            .and_then(|plugin| plugin.manifest.look.as_ref())
        {
            return Some(look.style);
        }
        let plugin = self
            .catalog
            .plugins
            .get(self.prefs.selected_look.as_deref()?)?;
        self.prefs
            .allows(plugin)
            .then(|| plugin.manifest.look.as_ref().map(|preset| preset.style))
            .flatten()
    }

    pub fn set_selected_look(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        if id == self.prefs.selected_look.as_deref() {
            return;
        }
        if let Some(id) = id
            && !self.catalog.plugins.get(id).is_some_and(|plugin| {
                self.prefs.allows(plugin) && plugin.manifest.look.is_some() && !self.recovering
            })
        {
            return;
        }
        self.prefs.selected_look = id.map(str::to_owned);
        self.save(cx);
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.review.is_some() || self.pending_draft {
            return;
        }
        let first = self.generation == 0;
        self.generation += 1;
        self.loading = true;
        let folder = self.folder.clone();
        let renderer = cx.svg_renderer();
        let job = cx.background_executor().spawn(async move {
            let catalog = files::load(&folder, &renderer);
            let prefs = first.then(|| files::read_preferences(&folder));
            let guard = prefs
                .as_ref()
                .filter(|prefs| prefs.enabled)
                .map(|_| files::begin_launch(&folder));
            (catalog, prefs, guard)
        });
        cx.spawn(async move |profile, cx: &mut AsyncApp| {
            let (catalog, prefs, guard) = job.await;
            drop(profile.update(cx, |profile, cx| {
                profile.loading = false;
                profile.failed = catalog.is_err() || guard.as_ref().is_some_and(Result::is_err);
                if let Some(prefs) = prefs {
                    profile.prefs = prefs;
                }
                if let Ok(catalog) = catalog {
                    profile.catalog = catalog;
                } else {
                    profile.catalog = Catalog::default();
                }
                let revoked = profile.prefs.reconcile(&profile.catalog);
                let stale_look =
                    profile.prefs.selected_look.is_some() && profile.selected_look().is_none();
                if stale_look {
                    profile.prefs.selected_look = None;
                }
                if guard
                    .as_ref()
                    .is_some_and(|status| !matches!(status, Ok(false)))
                {
                    profile.recovering = true;
                }
                if profile.recovering {
                    profile.prefs.enabled = false;
                }
                if revoked || stale_look || profile.recovering {
                    profile.save(cx);
                }
                if matches!(guard, Some(Ok(false))) {
                    profile.mark_healthy_later(cx);
                }
                cx.notify();
            }));
        })
        .detach();
        cx.notify();
    }

    fn mark_healthy_later(&self, cx: &Context<Self>) {
        let folder = self.folder.clone();
        let executor = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                executor.timer(Duration::from_secs(60)).await;
                files::clean_launch(&folder);
            })
            .detach();
    }

    fn save(&mut self, cx: &Context<Self>) {
        self.revision += 1;
        let revision = self.revision;
        let folder = self.folder.clone();
        let prefs = self.prefs.clone();
        let writes = Arc::clone(&self.writes);
        let job = cx.background_executor().spawn(async move {
            let mut written = writes
                .lock()
                .map_err(|_| std::io::Error::other("plugin preferences writer stopped"))?;
            if revision > *written {
                *written = revision;
                files::save_preferences(&folder, &prefs)?;
            }
            drop(written);
            Ok::<(), std::io::Error>(())
        });
        cx.spawn(async move |profile, cx: &mut AsyncApp| {
            if job.await.is_err() {
                drop(profile.update(cx, |profile, cx| {
                    if profile.revision == revision {
                        profile.failed = true;
                        profile.prefs.enabled = false;
                        cx.notify();
                    }
                }));
            }
        })
        .detach();
    }
}

pub(crate) fn disable_all(cx: &mut App) {
    let profiles = cx.default_global::<Profiles>();
    profiles.safe_mode = true;
    let instances: Vec<_> = profiles.instances.values().cloned().collect();
    for profile in instances {
        profile.update(cx, |profile, cx| {
            profile.recovering = true;
            profile.prefs.enabled = false;
            profile.prefs.selected_look = None;
            if !profile.review.as_ref().is_some_and(|review| review.saving) {
                profile.discard_review(super::DraftDecision::Reverted, cx);
            }
            profile.save(cx);
            cx.notify();
        });
    }
}

pub(crate) fn folder_is_usable(folder: &Path) -> bool {
    folder.is_absolute()
}

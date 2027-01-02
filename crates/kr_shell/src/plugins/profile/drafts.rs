//! Validated in-memory drafts and a reversible consent trial.

use std::{sync::Arc, time::Duration};

use gpui::{App, AsyncApp, Context, Task, WeakEntity};
use kr_core::plugin::manifest::{MAX_ASSET_BYTES, MAX_BYTES, MAX_ITEMS};

use super::{
    super::{
        Draft, DraftDecision, DraftResult, InstalledDraft,
        catalog::{Plugin, Source},
    },
    Profile, files,
};
use crate::ShellSession;

pub(crate) type Decision = Box<dyn FnOnce(u64, DraftDecision, &mut App)>;
pub(crate) type Validation = Box<dyn FnOnce(DraftResult, &mut App)>;

pub(crate) struct Review {
    pub plugin: Arc<Plugin>,
    pub previous: Option<Arc<Plugin>>,
    pub trial: bool,
    pub saving: bool,
    request: u64,
    decision: Decision,
    timeout: Option<Task<()>>,
}

impl Profile {
    pub fn submit(
        &mut self,
        draft: Draft,
        session: WeakEntity<ShellSession>,
        accepted: Validation,
        decision: Decision,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.pending_draft || self.review.is_some() || self.recovering {
            cx.defer(move |cx| accepted(DraftResult::Unavailable, cx));
            return;
        }
        if draft.json.len() > MAX_BYTES
            || draft.assets.len() > MAX_ITEMS
            || draft
                .assets
                .iter()
                .any(|asset| asset.bytes.len() > MAX_ASSET_BYTES)
        {
            let problems = files::problem(
                "plugin.json",
                "Draft is too large",
                "64 KiB manifest and up to eight 128 KiB images",
            );
            cx.defer(move |cx| accepted(DraftResult::Problems(problems), cx));
            return;
        }
        self.pending_draft = true;
        let request = draft.request;
        let renderer = cx.svg_renderer();
        let job = cx
            .background_executor()
            .spawn(async move { files::validate_draft(draft.json, draft.assets, &renderer) });
        cx.spawn(async move |profile, cx: &mut AsyncApp| {
            let result = job.await;
            drop(profile.update(cx, |profile, cx| {
                profile.pending_draft = false;
                let plugin = match result {
                    Ok(plugin) => plugin,
                    Err(problems) => {
                        cx.defer(move |cx| accepted(DraftResult::Problems(problems), cx));
                        return;
                    }
                };
                let previous = profile.catalog.plugins.get(&plugin.manifest.id).cloned();
                if profile.catalog.conflicts.contains(&plugin.manifest.id)
                    || previous
                        .as_ref()
                        .is_some_and(|previous| previous.source == Source::Folder)
                    || plugin.manifest.entry.is_some()
                {
                    cx.defer(move |cx| {
                        accepted(
                            DraftResult::Problems(files::problem(
                                "id",
                                "Draft cannot own this ID or entry",
                                "a new or AI-owned declarative plugin ID",
                            )),
                            cx,
                        );
                    });
                    return;
                }
                if profile.recovering || session.upgrade().is_none() {
                    cx.defer(move |cx| accepted(DraftResult::Unavailable, cx));
                    return;
                }
                profile.review = Some(Review {
                    plugin: Arc::new(plugin),
                    previous,
                    trial: false,
                    saving: false,
                    request,
                    decision,
                    timeout: None,
                });
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    if session
                        .update(cx, ShellSession::open_plugin_settings)
                        .is_ok_and(|result| result.is_ok())
                    {
                        accepted(DraftResult::WaitingForUser, cx);
                    } else {
                        accepted(DraftResult::Unavailable, cx);
                        drop(owner.update(cx, |profile, cx| {
                            profile.review = None;
                            cx.notify();
                        }));
                    }
                });
                cx.notify();
            }));
        })
        .detach();
    }

    pub fn try_review(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review.as_mut().filter(|review| !review.trial) else {
            return;
        };
        review.trial = true;
        review.timeout = Some(cx.spawn(async move |profile, cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            drop(profile.update(cx, |profile, cx| {
                if let Some(review) = profile.review.as_mut()
                    && let Some(task) = review.timeout.take()
                {
                    task.detach();
                }
                profile.discard_review(DraftDecision::Reverted, cx);
            }));
        }));
        cx.notify();
    }

    pub fn discard_review(&mut self, decision: DraftDecision, cx: &mut Context<Self>) {
        if let Some(review) = self.review.take() {
            let request = review.request;
            cx.defer(move |cx| (review.decision)(request, decision, cx));
            cx.notify();
        }
    }

    pub fn keep_review(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self
            .review
            .as_mut()
            .filter(|review| review.trial && !review.saving)
        else {
            return;
        };
        review.saving = true;
        review.timeout = None;
        let plugin = Arc::clone(&review.plugin);
        let request = review.request;
        let folder = self.folder.clone();
        let job = cx
            .background_executor()
            .spawn(async move { files::write_draft(&folder, &plugin) });
        cx.spawn(async move |profile, cx: &mut AsyncApp| {
            let result = job.await;
            drop(profile.update(cx, |profile, cx| {
                if result.is_err() {
                    profile.failed = true;
                    profile.discard_review(DraftDecision::Reverted, cx);
                    return;
                }
                let Some(review) = profile
                    .review
                    .take()
                    .filter(|review| review.request == request)
                else {
                    return;
                };
                let plugin = review.plugin;
                profile.prefs.enabled = !profile.recovering;
                profile.prefs.set(&plugin, true);
                if !profile.recovering && plugin.manifest.look.is_some() {
                    profile.prefs.selected_look = Some(plugin.manifest.id.clone());
                }
                profile
                    .catalog
                    .plugins
                    .insert(plugin.manifest.id.clone(), plugin);
                profile.save(cx);
                cx.defer(move |cx| (review.decision)(request, DraftDecision::Kept, cx));
                cx.notify();
            }));
        })
        .detach();
        cx.notify();
    }

    pub fn installed_drafts(&self) -> Vec<InstalledDraft> {
        self.catalog
            .plugins
            .values()
            .filter(|plugin| plugin.source == Source::Ai)
            .map(|plugin| InstalledDraft {
                id: plugin.manifest.id.clone(),
                json: plugin.json.clone(),
            })
            .collect()
    }
}

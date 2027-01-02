//! Per-window plugin subscriptions and the host-facing draft boundary.

use std::sync::Arc;

use gpui::{AnyElement, App, Context, Entity};
use kr_core::{
    model::settings::SettingsSection,
    plugin::{
        events::{EVENTS, UiEvent},
        slots::SlotId,
    },
    state::store::{Changes, Dirty},
};

use super::ShellSession;
use crate::plugins::{
    Draft, DraftDecision, DraftResult, InstalledDraft,
    catalog::Plugin,
    profile::{Profile, folder_is_usable},
    slots::{SlotBank, SlotSide},
};

#[derive(Default)]
pub(super) struct WindowPlugins {
    profile: Option<Entity<Profile>>,
    pub(super) active: Vec<Arc<Plugin>>,
    trial: Option<Arc<Plugin>>,
    slots: SlotBank,
    look: Option<kr_core::plugin::manifest::LookStyle>,
    changes: Changes,
    commands: Vec<&'static str>,
    pub(super) queued: bool,
    pub(super) recovery_notice: bool,
    pub(super) event_budget: usize,
}

impl WindowPlugins {
    pub(super) fn is_trial(&self, plugin: &Arc<Plugin>) -> bool {
        self.trial
            .as_ref()
            .is_some_and(|trial| Arc::ptr_eq(trial, plugin))
    }
}

impl ShellSession {
    pub(super) fn attach_plugins(&mut self, cx: &mut Context<Self>) {
        if self.plugins.profile.is_some() || self.store.window().theme.incognito {
            return;
        }
        let Some(folder) = self
            .host
            .plugin_directory()
            .filter(|folder| folder_is_usable(folder))
        else {
            return;
        };
        let profile = Profile::for_folder(folder, cx);
        cx.observe(&profile, |session, profile, cx| {
            session.sync_plugins(&profile, cx);
        })
        .detach();
        self.plugins.profile = Some(profile.clone());
        crate::plugins::track_session(cx.weak_entity(), cx);
        self.sync_plugins(&profile, cx);
    }

    pub(crate) fn plugin_profile(&self) -> Option<&Entity<Profile>> {
        self.plugins
            .profile
            .as_ref()
            .filter(|_| !self.store.window().theme.incognito)
    }

    fn sync_plugins(&mut self, profile: &Entity<Profile>, cx: &mut Context<Self>) {
        let profile = profile.read(cx);
        self.plugins.recovery_notice = profile.recovering;
        self.plugins.active.clear();
        self.plugins.trial = None;
        if self.presented && !self.store.window().theme.incognito {
            self.plugins.active.extend(profile.active().cloned());
            self.plugins.trial = profile.trial().cloned();
        }
        let look = if self.store.window().theme.incognito {
            None
        } else {
            profile.selected_look()
        };
        let look_changed = std::mem::replace(&mut self.plugins.look, look) != look;
        self.plugins.changes = Changes::EMPTY;
        self.plugins.commands.clear();
        // A look redraw marks tabs dirty without changing their browser state.
        self.plugins.event_budget = 0;
        let counter = self.plugin_tab_count();
        let mount_changed = self.plugins.slots.update(
            &self.plugins.active,
            self.plugins.trial.as_ref(),
            counter,
            &cx.weak_entity(),
            cx,
        );
        if mount_changed || self.plugins.recovery_notice {
            for signal in [
                &self.sidebar_signal,
                &self.toolbar_signal,
                &self.command_bar_signal,
                &self.menu_signal,
            ] {
                signal.update(cx, |_, cx| cx.notify());
            }
            self.start_page_signal().update(cx, |_, cx| cx.notify());
        }
        self.settings_signal.update(cx, |_, cx| cx.notify());
        if look_changed {
            let changes = self.store.set_plugin_look(look.map(|style| style.base));
            self.apply_changes(changes | Dirty::Theme.into(), cx);
        }
        self.plugins.event_budget = 8;
    }

    pub(super) fn reconcile_plugins(&mut self, cx: &mut Context<Self>) {
        if let Some(profile) = self.plugins.profile.clone() {
            self.sync_plugins(&profile, cx);
        } else if self.presented {
            self.attach_plugins(cx);
        }
    }

    pub(crate) fn plugin_look(&self) -> Option<kr_core::plugin::manifest::LookStyle> {
        self.plugins.look
    }

    pub(crate) fn plugin_slot(&self, slot: SlotId, side: SlotSide, cx: &App) -> Option<AnyElement> {
        self.plugins
            .slots
            .render(slot, side, self.resolved_theme(cx), cx)
    }

    pub(crate) fn plugin_slot_height(&self, slot: SlotId, cx: &App) -> f32 {
        self.plugins.slots.height(slot, self.resolved_theme(cx), cx)
    }

    fn plugin_tab_count(&self) -> usize {
        if !SlotBank::uses_counter(&self.plugins.active) {
            return 0;
        }
        let space = self.store.workspaces().active();
        self.store
            .tabs()
            .tabs()
            .iter()
            .filter(|tab| tab.space == space)
            .count()
    }

    pub(super) fn follow_plugin_changes(&mut self, changes: Changes, cx: &mut Context<Self>) {
        if changes.has(Dirty::Tabs) || changes.has(Dirty::Spaces) {
            let counter = self.plugin_tab_count();
            self.plugins.slots.set_counter(counter, cx);
        }
        for (_, event, dirty) in EVENTS {
            if changes.has(dirty) && self.wants_plugin_event(UiEvent::State(event)) {
                self.plugins.changes |= dirty.into();
            }
        }
        if !self.plugins.changes.is_empty() {
            self.queue_plugin_events(cx);
        }
    }

    pub(super) fn finish_plugin_command(&mut self, command: &'static str, cx: &mut Context<Self>) {
        if self.wants_plugin_event(UiEvent::CommandFinished(command))
            && !self.plugins.commands.contains(&command)
        {
            self.plugins.commands.push(command);
            self.queue_plugin_events(cx);
        }
    }

    fn queue_plugin_events(&mut self, cx: &mut Context<Self>) {
        if self.plugins.queued {
            return;
        }
        self.plugins.queued = true;
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| {
                session.plugins.queued = false;
                let changes = std::mem::take(&mut session.plugins.changes);
                for (_, event, dirty) in EVENTS {
                    if changes.has(dirty) {
                        session.deliver_plugin_event(UiEvent::State(event), cx);
                    }
                }
                let mut commands = std::mem::take(&mut session.plugins.commands);
                for &command in &commands {
                    session.deliver_plugin_event(UiEvent::CommandFinished(command), cx);
                }
                commands.clear();
                session.plugins.commands = commands;
            }));
        });
    }

    pub(crate) fn open_plugin_settings(
        &mut self,
        cx: &mut Context<Self>,
    ) -> kr_core::core::result::Result {
        self.open_settings(Some(SettingsSection::Plugins), cx)
    }

    /// Validates a user-requested draft, then opens Krypton's own consent page.
    pub fn submit_plugin_draft(
        &self,
        draft: Draft,
        validated: impl FnOnce(DraftResult, &mut App) + 'static,
        decided: impl FnOnce(u64, DraftDecision, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let allowed = self.presented
            && self.store.dialogs().is_empty()
            && self.store.permissions().prompt().is_none();
        let Some(profile) = self.plugin_profile().cloned().filter(|_| allowed) else {
            cx.defer(move |cx| validated(DraftResult::Unavailable, cx));
            return;
        };
        let owner = cx.weak_entity();
        profile.update(cx, |profile, cx| {
            profile.submit(draft, owner, Box::new(validated), Box::new(decided), cx);
        });
    }

    /// Returns manifests for AI-owned plugins in this regular profile.
    pub fn installed_plugin_drafts(&self, cx: &App) -> Vec<InstalledDraft> {
        self.plugin_profile()
            .map_or_else(Vec::new, |profile| profile.read(cx).installed_drafts())
    }

    pub(crate) fn recovery_notice(&self) -> bool {
        self.plugins.recovery_notice
    }

    /// Handles the reserved recovery chord before any native shortcut or plugin.
    pub fn pause_plugins(&mut self, cx: &mut Context<Self>) {
        crate::plugins::profile::disable_all(cx);
        self.announce_plugin_recovery(cx);
    }

    pub(crate) fn announce_plugin_recovery(&mut self, cx: &mut Context<Self>) {
        if !self.plugins.recovery_notice {
            self.plugins.recovery_notice = true;
            self.sidebar_signal.update(cx, |_, cx| cx.notify());
            self.toolbar_signal.update(cx, |_, cx| cx.notify());
        }
        let _shown = self.show_notification(kr_i18n::t!("plugins-paused").to_string(), cx);
    }

    /// Routes a non-built-in profile shortcut offered by the host.
    pub fn handle_plugin_shortcut(
        &mut self,
        key: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = key.modifiers;
        if self.plugins.active.is_empty()
            || self.store.window().theme.incognito
            || !modifiers.control
            || !modifiers.alt
            || modifiers.platform
            || self.has_owning_transient_surface()
            || self.store.settings().open
            || self.store.onboarding().open
            || !self.store.dialogs().is_empty()
        {
            return false;
        }
        let prefix = if modifiers.shift {
            "ctrl-shift-alt-"
        } else {
            "ctrl-alt-"
        };
        let actions = self
            .plugins
            .active
            .iter()
            .filter(|plugin| !self.plugins.is_trial(plugin))
            .find_map(|plugin| {
                let shortcut = plugin.manifest.shortcuts.iter().find(|shortcut| {
                    shortcut
                        .key
                        .strip_prefix(prefix)
                        .is_some_and(|name| name.eq_ignore_ascii_case(&key.key))
                })?;
                plugin.manifest.commands.iter().find_map(|(name, actions)| {
                    (name == &shortcut.command).then(|| actions.clone())
                })
            });
        let Some(actions) = actions else { return false };
        self.plugins.event_budget = 8;
        self.run_plugin_actions(&actions, cx);
        true
    }
}

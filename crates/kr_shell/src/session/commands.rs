//! One dispatch point for semantic interface actions.

use std::rc::Rc;

use gpui::{App, Context, Modifiers, WeakEntity};
use kr_core::{
    command::{
        CommandOrigin, HookPolicy, UiCommand, layout::LayoutAction, library::LibraryAction,
        navigation::NavigationAction, spaces::SpaceAction, tabs::TabAction,
    },
    core::ids::{SpaceId, TabId},
    model::{menu::MenuKind, navigation::NavCommand, tabs::TabFlag},
    plugin::{
        actions::{Action, Condition, RuleEffect, Target, When},
        events::UiEvent,
    },
};
use kr_i18n::t;

use super::ShellSession;

pub(crate) const fn click_origin(modifiers: Modifiers) -> CommandOrigin {
    if modifiers.shift {
        CommandOrigin::Shift
    } else {
        CommandOrigin::User
    }
}

pub(crate) fn request(
    session: &WeakEntity<ShellSession>,
    command: UiCommand<'_>,
    origin: CommandOrigin,
    cx: &mut App,
) {
    drop(session.update(cx, |session, cx| session.dispatch(command, origin, cx)));
}

impl ShellSession {
    /// Dispatches a semantic command from a view.
    pub fn dispatch(
        &mut self,
        command: UiCommand<'_>,
        origin: CommandOrigin,
        cx: &mut Context<Self>,
    ) {
        let _executed = self.dispatch_core(command, origin, cx);
    }

    pub(crate) fn dispatch_mouse_close(
        &mut self,
        tab: TabId,
        origin: CommandOrigin,
        cx: &mut Context<Self>,
    ) -> bool {
        self.dispatch_core(UiCommand::Tabs(TabAction::Close(tab)), origin, cx)
    }

    fn dispatch_core(
        &mut self,
        command: UiCommand<'_>,
        origin: CommandOrigin,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.plugins.active.is_empty() || origin == CommandOrigin::Plugin {
            self.execute_command(command, None, cx);
            return true;
        }
        self.plugins.event_budget = 8;
        let spec = command.spec();
        if spec.policy == HookPolicy::Sealed {
            self.execute_command(command, None, cx);
            return true;
        }
        let mut extra = Vec::new();
        let mut decision = None;
        if spec.policy == HookPolicy::Interceptable {
            for plugin in &self.plugins.active {
                for rule in &plugin.manifest.rules {
                    if rule.when != When::Before(spec.name)
                        || (self.plugins.is_trial(plugin)
                            && !matches!(rule.effect, RuleEffect::Cancel))
                        || !self.condition_matches(rule.condition, command, origin)
                    {
                        continue;
                    }
                    match &rule.effect {
                        RuleEffect::Run(actions) if extra.is_empty() => extra.extend(actions),
                        RuleEffect::Run(_) => {}
                        effect @ (RuleEffect::Change(_) | RuleEffect::Cancel) => {
                            decision = Some((effect.clone(), rule.condition));
                            break;
                        }
                    }
                }
                if decision.is_some() {
                    break;
                }
            }
        }
        let original = match decision {
            Some((RuleEffect::Cancel, condition)) => {
                if condition == Condition::PinnedWithoutShift {
                    let _shown =
                        self.show_notification(t!("plugins-pinned-hold-shift").to_string(), cx);
                }
                return false;
            }
            Some((RuleEffect::Change(action), _)) => {
                self.run_plugin_actions([action].as_slice(), cx);
                false
            }
            Some((RuleEffect::Run(_), _)) | None => {
                let finished = self
                    .wants_plugin_event(UiEvent::CommandFinished(spec.name))
                    .then_some(spec.name);
                self.execute_command(command, finished, cx);
                true
            }
        };
        self.run_plugin_actions(&extra, cx);
        original
    }

    pub(super) fn plugin_menu_opened(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        use kr_core::command::menus::MenuAction;
        let spec = UiCommand::Menu(MenuAction::Open(kind)).spec();
        if spec.policy != HookPolicy::Sealed {
            self.finish_plugin_command(spec.name, cx);
        }
    }

    fn execute_command(
        &mut self,
        command: UiCommand<'_>,
        finished: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let browser = Rc::clone(&self.browser);
        match command {
            UiCommand::Tabs(action) => defer_command(finished, cx, move |cx| match action {
                TabAction::New => browser.new_tab(cx),
                TabAction::Activate(tab) => browser.activate_tab(tab, cx),
                TabAction::Close(tab) => browser.close_tab(tab, cx),
                TabAction::Sleep(tab) => browser.sleep_tab(tab, cx),
                TabAction::ResetPinned(tab) => browser.reset_pinned_tab(tab, cx),
                TabAction::Move { tab, space, index } => browser.move_tab(tab, space, index, cx),
                TabAction::Flags { tab, mask, values } => {
                    browser.set_tab_flags(tab, mask, values, cx);
                }
            }),
            UiCommand::Navigation(NavigationAction::Step(step)) => {
                defer_command(finished, cx, move |cx| browser.nav_command(step, cx));
            }
            UiCommand::Navigation(NavigationAction::Open { text, disposition }) => {
                let text = text.to_owned();
                cx.defer(move |cx| browser.navigate(&text, disposition, cx));
            }
            UiCommand::Spaces(action) => defer_command(finished, cx, move |cx| match action {
                SpaceAction::Select(space) => browser.select_space(space, cx),
                SpaceAction::Move { space, index } => {
                    if browser.move_space(space, index, cx).is_err() {
                        log::warn!("spaces: the browser rejected a move");
                    }
                }
            }),
            UiCommand::Folders(folder) => {
                let name = folder.name.to_owned();
                let glyph = folder.glyph.to_owned();
                let source = folder.live_source.to_owned();
                let data = kr_core::model::folder::FolderCommand {
                    name: "",
                    glyph: "",
                    live_source: "",
                    ..folder
                };
                defer_command(finished, cx, move |cx| {
                    let command = kr_core::model::folder::FolderCommand {
                        name: &name,
                        glyph: &glyph,
                        live_source: &source,
                        ..data
                    };
                    drop(browser.folder_command(&command, cx));
                });
            }
            UiCommand::Layout(action) => defer_command(finished, cx, move |cx| match action {
                LayoutAction::ToggleSidebar(toggle) => browser.toggle_sidebar(toggle, cx),
                LayoutAction::SetPreferences(prefs) => browser.set_layout_prefs(prefs, cx),
                LayoutAction::CommitSettings(prefs) => {
                    if let Some(width) = prefs.sidebar_width {
                        browser.resize_sidebar(width, cx);
                    }
                    browser.set_layout_prefs(prefs, cx);
                }
                LayoutAction::ResizeSidebar(width) => browser.resize_sidebar(width, cx),
            }),
            UiCommand::Window(action) => {
                defer_command(finished, cx, move |cx| browser.window_command(action, cx));
            }
            UiCommand::Library(LibraryAction::Toggle) => {
                defer_command(finished, cx, move |cx| browser.toggle_library(cx));
            }
            UiCommand::Library(LibraryAction::Select(section)) => {
                self.update_library(cx, |store| store.select_library_section(section));
            }
            UiCommand::Library(LibraryAction::Dismiss) => self.dismiss_library(cx),
            UiCommand::Settings(kr_core::command::settings::SettingsAction::Open(section)) => {
                let _opened = self.open_settings(Some(section), cx);
            }
            UiCommand::Settings(kr_core::command::settings::SettingsAction::EnterSafeMode) => {
                self.pause_plugins(cx);
            }
            UiCommand::Menu(_)
            | UiCommand::Settings(kr_core::command::settings::SettingsAction::Edit) => {}
        }
    }

    fn condition_matches(
        &self,
        condition: Condition,
        command: UiCommand<'_>,
        origin: CommandOrigin,
    ) -> bool {
        match condition {
            Condition::Always => true,
            Condition::PinnedWithoutShift => {
                origin != CommandOrigin::Shift
                    && matches!(command, UiCommand::Tabs(TabAction::Close(id) | TabAction::Activate(id) | TabAction::Sleep(id))
                        if self.store.tabs().find(id).is_some_and(|tab| tab.flags.has(TabFlag::Pinned)))
            }
        }
    }

    fn resolve_tab(&self, target: Target) -> Option<TabId> {
        match target {
            Target::Active => self.store.tabs().active(),
            Target::Menu => self
                .store
                .menu()
                .filter(|menu| menu.request.kind == MenuKind::Tab)
                .and_then(|menu| TabId::from_raw(menu.request.target)),
        }
        .filter(|tab| self.store.tabs().find(*tab).is_some())
    }

    fn resolve_space(&self, target: Target) -> Option<SpaceId> {
        match target {
            Target::Active => self.store.workspaces().active(),
            Target::Menu => self
                .store
                .menu()
                .filter(|menu| menu.request.kind == MenuKind::Space)
                .and_then(|menu| SpaceId::from_raw(menu.request.target)),
        }
        .filter(|space| self.store.workspaces().find(*space).is_some())
    }

    pub(crate) fn run_plugin_actions(&mut self, actions: &[Action], cx: &mut Context<Self>) {
        if self.plugins.active.is_empty() || self.store.window().theme.incognito {
            return;
        }
        for action in actions {
            let command = match *action {
                Action::NewTab => Some(UiCommand::Tabs(TabAction::New)),
                Action::ActivateTab(target) => self
                    .resolve_tab(target)
                    .map(|tab| UiCommand::Tabs(TabAction::Activate(tab))),
                Action::CloseTab(target) => self
                    .resolve_tab(target)
                    .map(|tab| UiCommand::Tabs(TabAction::Close(tab))),
                Action::SleepTab(target) if self.browser.can_sleep_tabs() => self
                    .resolve_tab(target)
                    .map(|tab| UiCommand::Tabs(TabAction::Sleep(tab))),
                Action::Back => Some(UiCommand::Navigation(NavigationAction::Step(
                    NavCommand::Back,
                ))),
                Action::Forward => Some(UiCommand::Navigation(NavigationAction::Step(
                    NavCommand::Forward,
                ))),
                Action::Reload => Some(UiCommand::Navigation(NavigationAction::Step(
                    NavCommand::Reload,
                ))),
                Action::SelectSpace(target) if self.browser.can_switch_space() => self
                    .resolve_space(target)
                    .map(|space| UiCommand::Spaces(SpaceAction::Select(space))),
                Action::SleepTab(_) | Action::SelectSpace(_) => None,
                Action::ToggleLibrary => Some(UiCommand::Library(LibraryAction::Toggle)),
            };
            if let Some(command) = command {
                self.dispatch(command, CommandOrigin::Plugin, cx);
            }
        }
    }

    pub(crate) fn plugin_button(
        &mut self,
        slot: kr_core::plugin::slots::SlotId,
        plugin: &std::sync::Arc<crate::plugins::catalog::Plugin>,
        actions: &[Action],
        cx: &mut Context<Self>,
    ) {
        if !self.plugins.is_trial(plugin)
            && self
                .plugins
                .active
                .iter()
                .any(|active| std::sync::Arc::ptr_eq(active, plugin))
        {
            use kr_core::plugin::slots::SlotId;
            let menu_id = if matches!(slot, SlotId::MenuApp | SlotId::MenuTab | SlotId::MenuSpace) {
                let Some(menu) = self.store.menu().filter(|menu| {
                    crate::plugins::mount::menu_slot(menu.request.kind) == Some(slot)
                }) else {
                    return;
                };
                Some(menu.request.id)
            } else {
                None
            };
            self.plugins.event_budget = 8;
            self.run_plugin_actions(actions, cx);
            if let Some(menu_id) = menu_id {
                let _closed = self.dismiss_menu(menu_id, cx);
            }
        }
    }

    pub(super) fn wants_plugin_event(&self, event: UiEvent) -> bool {
        self.plugins.event_budget > 0 && self.event_actions(event).next().is_some()
    }

    fn event_actions(&self, event: UiEvent) -> impl Iterator<Item = &[Action]> {
        let trigger = match event {
            UiEvent::State(event) => When::Changed(event),
            UiEvent::CommandFinished(command) => When::Finished(command),
        };
        self.plugins
            .active
            .iter()
            .filter(|plugin| !self.plugins.is_trial(plugin))
            .flat_map(|plugin| plugin.manifest.rules.iter())
            .filter_map(move |rule| {
                if rule.when == trigger
                    && let RuleEffect::Run(actions) = &rule.effect
                {
                    Some(actions.as_slice())
                } else {
                    None
                }
            })
    }

    pub(super) fn deliver_plugin_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        if self.plugins.event_budget == 0 {
            return;
        }
        let actions: Vec<_> = self
            .event_actions(event)
            .flatten()
            .take(16)
            .copied()
            .collect();
        if !actions.is_empty() {
            self.plugins.event_budget -= 1;
            self.run_plugin_actions(&actions, cx);
        }
    }
}

fn defer_command(
    finished: Option<&'static str>,
    cx: &mut Context<ShellSession>,
    run: impl FnOnce(&mut App) + 'static,
) {
    if let Some(finished) = finished {
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            run(cx);
            drop(session.update(cx, |session, cx| {
                session.finish_plugin_command(finished, cx);
            }));
        });
    } else {
        cx.defer(run);
    }
}

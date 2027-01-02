//! Executable declarative commands. Arguments resolve inside the owning window.

use super::events::StateEvent;
use crate::command::{CommandSpec, library, navigation, spaces, tabs};

/// Which contextual ID to use. A plugin cannot choose another window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Active,
    Menu,
}

/// Commands declarative plugins can request. This is an explicit allowlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTab,
    ActivateTab(Target),
    CloseTab(Target),
    SleepTab(Target),
    Back,
    Forward,
    Reload,
    SelectSpace(Target),
    ToggleLibrary,
}

impl Action {
    /// Stable semantic name used for a declared command capability.
    pub const fn name(self) -> &'static str {
        match self {
            Self::NewTab => tabs::NEW.name,
            Self::ActivateTab(_) => tabs::ACTIVATE.name,
            Self::CloseTab(_) => tabs::CLOSE.name,
            Self::SleepTab(_) => tabs::SLEEP.name,
            Self::Back => navigation::BACK.name,
            Self::Forward => navigation::FORWARD.name,
            Self::Reload => navigation::RELOAD.name,
            Self::SelectSpace(_) => spaces::SELECT.name,
            Self::ToggleLibrary => library::TOGGLE.name,
        }
    }
}

/// The wire name, argument description, and constructor for an action.
pub struct ActionSpec {
    pub command: CommandSpec,
    pub target: bool,
    pub make: fn(Target) -> Action,
}

/// Shared by the reader and the schema generator.
pub const ACTIONS: [ActionSpec; 9] = [
    action(tabs::NEW, false, |_| Action::NewTab),
    action(tabs::ACTIVATE, true, Action::ActivateTab),
    action(tabs::CLOSE, true, Action::CloseTab),
    action(tabs::SLEEP, true, Action::SleepTab),
    action(navigation::BACK, false, |_| Action::Back),
    action(navigation::FORWARD, false, |_| Action::Forward),
    action(navigation::RELOAD, false, |_| Action::Reload),
    action(spaces::SELECT, true, Action::SelectSpace),
    action(library::TOGGLE, false, |_| Action::ToggleLibrary),
];

const fn action(command: CommandSpec, target: bool, make: fn(Target) -> Action) -> ActionSpec {
    ActionSpec {
        command,
        target,
        make,
    }
}

/// Accepted target names in manifests.
pub const TARGETS: [(&str, Target); 2] = [("active", Target::Active), ("menu", Target::Menu)];

/// An optional, bounded rule predicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Always,
    PinnedWithoutShift,
}

/// Accepted rule predicates in manifests.
pub const CONDITIONS: [(&str, Condition); 2] = [
    ("always", Condition::Always),
    ("pinned_without_shift", Condition::PinnedWithoutShift),
];

/// Commands whose completion can be requested by a declarative observer.
pub fn observable_names() -> impl Iterator<Item = &'static str> {
    ACTIONS.iter().map(|entry| entry.command.name).chain([
        crate::command::UiCommand::Menu(crate::command::menus::MenuAction::Open(
            crate::model::menu::MenuKind::App,
        ))
        .spec()
        .name,
        crate::command::UiCommand::Menu(crate::command::menus::MenuAction::Open(
            crate::model::menu::MenuKind::Tab,
        ))
        .spec()
        .name,
        crate::command::UiCommand::Menu(crate::command::menus::MenuAction::Open(
            crate::model::menu::MenuKind::Space,
        ))
        .spec()
        .name,
        crate::command::UiCommand::Layout(crate::command::layout::LayoutAction::ResizeSidebar(0.0))
            .spec()
            .name,
        crate::command::UiCommand::Window(crate::model::window::WindowCommand::Minimize)
            .spec()
            .name,
        crate::command::UiCommand::Window(crate::model::window::WindowCommand::ToggleMaximize)
            .spec()
            .name,
    ])
}

/// Which event causes the rule to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Before(&'static str),
    Finished(&'static str),
    Changed(StateEvent),
}

/// A before-rule decision or a list of commands to run after delivery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleEffect {
    Run(Vec<Action>),
    Change(Action),
    Cancel,
}

/// A manifest rule with no executable code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub when: When,
    pub condition: Condition,
    pub effect: RuleEffect,
}

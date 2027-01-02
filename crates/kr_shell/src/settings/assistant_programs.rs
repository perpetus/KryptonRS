//! The programs on this computer that may use the browser, on the AI page.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, SharedString, Window, div};
use kr_core::{
    core::ids::AgentRecordId,
    model::{
        agent::{AgentCommand, AgentOption, ProviderMark},
        agent_programs::{
            AgentProgram, ProgramAccess, ProgramAction, ProgramConnection, ProgramFlag,
        },
        settings::SettingsSection,
        ui_text::assistant::AssistantText,
    },
};
use kr_i18n::t;
use kr_ui::{
    ComboBox, ComboBoxItem,
    tokens::{model_picker::PROVIDER_ROW_TILE, settings::SETTINGS},
};

use super::{
    SettingsView,
    assistant::AssistantPage,
    browser_rows::{RowButton, focusable_button},
};
use crate::assistant::{
    permission_text::{access_help, access_name},
    provider_tile::ProviderTile,
};

impl SettingsView {
    /// Asks the browser for the programs each time the page comes up. They can
    /// have been installed or removed since.
    pub(super) fn list_programs(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let guard = session.read(cx);
        let settings = guard.store().settings();
        let shown = settings.open && settings.section == SettingsSection::Assistant;
        let visit = (shown && guard.store().agent().enabled()).then_some(settings.open_serial);
        if std::mem::replace(&mut self.programs_listed, visit) == visit || visit.is_none() {
            return;
        }
        cx.defer(move |cx| {
            session.update(cx, |session, cx| {
                session.program_action(ProgramAction::List, cx);
            });
        });
    }
}

/// The tile of a program, which has the mark of its provider.
fn tile(name: &str, icon: &str, cx: &App) -> AnyElement {
    let mark = ProviderMark {
        icon: icon.to_owned(),
        name: name.to_owned(),
        order: 0,
    };
    ProviderTile::of_mark(&mark).render(PROVIDER_ROW_TILE, cx)
}

/// Controls of a row next to each other, or below each other in a narrow
/// window.
fn controls(children: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(SETTINGS.row_gap)
        .children(children)
        .into_any_element()
}

fn program_state(program: &AgentProgram) -> SharedString {
    let flags = program.flags;
    let state = if flags.has(ProgramFlag::ChangeFailed) {
        t!("assistant-program-tools-failed")
    } else if flags.has(ProgramFlag::Allowed) {
        access_help(program.access)
    } else if flags.has(ProgramFlag::HasTools) {
        t!("assistant-program-asks-first")
    } else if flags.has(ProgramFlag::TakesTools) {
        t!("assistant-program-no-tools")
    } else {
        t!("assistant-program-by-hand")
    };
    if program.signer.is_empty() {
        return state;
    }
    let signer = t!("assistant-program-signer", name = program.signer.as_str());
    format!("{state} {signer}").into()
}

impl AssistantPage<'_> {
    pub(super) fn programs(&self, cx: &App) -> AnyElement {
        use AssistantText as Text;
        let mut rows = vec![self.toggle_row(
            [Text::ProgramAccess, Text::ProgramAccessHelp],
            AgentOption::AcceptsPrograms,
            AgentCommand::SetProgramAccess,
        )];
        if self.agent.options.has(AgentOption::AcceptsPrograms) {
            let programs = self.agent.programs().iter();
            rows.extend(programs.map(|program| self.program(program, cx)));
            rows.push(self.other_program(cx));
        }
        let connections = self.agent.connections().iter();
        rows.extend(connections.map(|program| self.connection(program, cx)));
        rows.push(self.toggle_row(
            [Text::SuggestHandOver, Text::SuggestHandOverHelp],
            AgentOption::SuggestsHandOver,
            AgentCommand::SetHandOverSuggestions,
        ));
        self.section(t!("assistant-programs"), rows)
    }

    /// What `access` allows, as a dropdown of a program or a connection.
    fn access_choice(
        &self,
        id: &SharedString,
        name: &str,
        current: ProgramAccess,
        action: impl Fn(ProgramAccess) -> ProgramAction + 'static,
    ) -> AnyElement {
        let items = ProgramAccess::ALL
            .map(|access| ComboBoxItem::option(access_name(access)))
            .into();
        let on_toggle = Rc::clone(self.on_toggle_dropdown);
        let on_command = Rc::clone(self.on_command());
        let toggled = id.clone();
        ComboBox::new(
            id.clone(),
            t!("assistant-program-access-of", name = name),
            items,
        )
        .selected(
            ProgramAccess::ALL
                .iter()
                .position(|access| *access == current),
        )
        .open(self.open_dropdown == Some(id))
        .surface_color(self.style.surface)
        .border_color(self.style.border)
        .text_color(self.style.foreground)
        .secondary_color(self.style.secondary)
        .on_toggle_open(move |next, window: &mut Window, cx: &mut App| {
            on_toggle(next.then(|| toggled.clone()), window, cx);
        })
        .on_select(move |index, window: &mut Window, cx: &mut App| {
            if let Some(access) = ProgramAccess::ALL.get(index) {
                on_command(AgentCommand::Program(action(*access)), window, cx);
            }
        })
        .into_any_element()
    }

    fn program_button(
        &self,
        (kind, id): (&str, AgentRecordId),
        [name, label]: [SharedString; 2],
        enabled: bool,
        action: ProgramAction,
        cx: &App,
    ) -> AnyElement {
        let on_command = Rc::clone(self.on_command());
        focusable_button(
            RowButton {
                id: format!("assistant-program-{kind}-{}", id.get()).into(),
                name,
                label,
                enabled,
            },
            self.style,
            move |window, cx| on_command(AgentCommand::Program(action.clone()), window, cx),
            cx,
        )
    }

    /// An installed program, or one that the user always allows.
    fn program(&self, program: &AgentProgram, cx: &App) -> AnyElement {
        let id = program.id;
        let name = program.name.as_str();
        let flags = program.flags;
        let mut children = Vec::new();
        if flags.has(ProgramFlag::Allowed) {
            children.push(self.access_choice(
                &format!("assistant-program-access-{}", id.get()).into(),
                name,
                program.access,
                move |access| ProgramAction::SetAccess(id, access),
            ));
            children.push(self.program_button(
                ("forget", id),
                [
                    t!("assistant-program-forget-name", name = name),
                    t!("assistant-program-forget"),
                ],
                true,
                ProgramAction::Forget(id),
                cx,
            ));
        }
        if flags.has(ProgramFlag::TakesTools) {
            let changing = flags.has(ProgramFlag::Changing);
            let (spoken, label, action) = if flags.has(ProgramFlag::HasTools) {
                (
                    t!("assistant-program-remove-name", name = name),
                    t!("assistant-program-remove"),
                    ProgramAction::RemoveTools(id),
                )
            } else {
                (
                    t!("assistant-program-add-name", name = name),
                    t!("assistant-program-add"),
                    ProgramAction::AddTools(id),
                )
            };
            let label = if changing {
                t!("assistant-program-changing")
            } else {
                label
            };
            children.push(self.program_button(
                ("tools", id),
                [spoken, label],
                !changing,
                action,
                cx,
            ));
        }
        self.row(program.name.clone().into())
            .leading(tile(name, &program.icon, cx))
            .description(program_state(program))
            .control(controls(children))
            .into_any_element()
    }

    /// For programs that the browser doesn't know.
    fn other_program(&self, cx: &App) -> AnyElement {
        let copy = self.command_button(
            "assistant-program-copy".into(),
            [
                t!("assistant-program-copy-name"),
                t!("assistant-program-copy"),
            ],
            AgentCommand::Program(ProgramAction::CopySetup),
            cx,
        );
        self.row(t!("assistant-program-other"))
            .description(t!("assistant-program-other-help"))
            .control(copy)
            .into_any_element()
    }

    /// A program that uses the browser now.
    fn connection(&self, program: &ProgramConnection, cx: &App) -> AnyElement {
        let id = program.id;
        let name = program.name.as_str();
        let access = self.access_choice(
            &format!("assistant-connection-access-{}", id.get()).into(),
            name,
            program.access,
            move |access| ProgramAction::SetConnectionAccess(id, access),
        );
        let stop = self.program_button(
            ("stop", id),
            [
                t!("assistant-program-stop-name", name = name),
                t!("assistant-program-stop"),
            ],
            true,
            ProgramAction::Disconnect(id),
            cx,
        );
        let state = if program.activity.is_empty() {
            t!("assistant-program-connected")
        } else {
            t!(
                "assistant-program-connected-doing",
                activity = program.activity.as_str()
            )
        };
        self.row(program.name.clone().into())
            .leading(tile(name, &program.icon, cx))
            .description(state)
            .control(controls([access, stop]))
            .into_any_element()
    }
}

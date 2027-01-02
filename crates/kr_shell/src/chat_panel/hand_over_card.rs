//! The card that hands the chat's task to a program on this computer. It shows
//! everything the program gets, and nothing starts before the user agrees.

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Pixels, Role, SharedString, Size, div};
use kr_core::{
    model::agent_programs::{AgentProgram, HandOver, HandOverFlag, ProgramAccess, ProgramAction},
    state::chat_panel::HandOverForm,
};
use kr_ui::{ActiveTheme as _, FocusStop, IconRole, tokens::chat_panel::CHAT_PANEL};

use super::parts::{card, card_heading, choice, command, link, note, quoted};
use crate::{
    ShellSession,
    assistant::permission_text::{access_help, access_name},
};

/// The card, with the field for the task inside.
pub(super) struct HandOverCard<'a> {
    pub(super) card: &'a HandOver,
    pub(super) form: &'a HandOverForm,
    /// The field for the task, and its size.
    pub(super) task: Option<AnyElement>,
    pub(super) task_size: Size<Pixels>,
    pub(super) session: &'a Entity<ShellSession>,
}

impl HandOverCard<'_> {
    pub(super) fn render(mut self, cx: &App) -> AnyElement {
        let task = self.task.take();
        let program = self
            .form
            .program
            .and_then(|id| self.card.programs.iter().find(|program| program.id == id));
        let name = program.map_or("", |program| program.name.as_str());
        let title = if program.is_some() {
            kr_i18n::t!("assistant-hand-over-title", name = name)
        } else {
            kr_i18n::t!("assistant-hand-over-none")
        };
        let failed = self.card.flags.has(HandOverFlag::Failed);
        let mut body = card(cx)
            .id("chat-hand-over")
            .role(Role::Group)
            .aria_label(title.clone())
            .p(CHAT_PANEL.card_padding)
            .flex()
            .flex_col()
            .gap(CHAT_PANEL.card_gap)
            .child(card_heading(IconRole::Terminal, title, cx))
            .children(self.reason().map(|reason| note(reason, cx)))
            .when(failed && program.is_some(), |body| {
                body.child(
                    note(kr_i18n::t!("assistant-hand-over-failed", name = name), cx)
                        .text_color(cx.theme().search.input),
                )
            });
        if program.is_none() {
            return body
                .child(note(kr_i18n::t!("assistant-hand-over-none-help"), cx))
                .child(self.commands(None, cx))
                .into_any_element();
        }
        if self.card.programs.len() > 1 {
            body = body.child(self.programs(cx));
        }
        body.child(self.access(cx))
            .child(note(access_help(self.form.access), cx))
            .child(note(kr_i18n::t!("assistant-hand-over-risk"), cx))
            .child(note(
                kr_i18n::t!("assistant-hand-over-task", name = name),
                cx,
            ))
            .children(task.map(|task| {
                quoted(cx).child(
                    div()
                        .w(self.task_size.width)
                        .h(self.task_size.height)
                        .child(task),
                )
            }))
            .child(self.folder(cx))
            .child(self.commands(program, cx))
            .into_any_element()
    }

    /// Why the card is there, where the user didn't ask for it.
    fn reason(&self) -> Option<SharedString> {
        if !self.card.reason.is_empty() {
            return Some(self.card.reason.clone().into());
        }
        let suggested = self.card.flags.has(HandOverFlag::Suggested);
        suggested.then(|| kr_i18n::t!("assistant-hand-over-suggested"))
    }

    fn programs(&self, cx: &App) -> AnyElement {
        let choices = self
            .card
            .programs
            .iter()
            .enumerate()
            .map(|(index, program)| {
                let session = self.session.clone();
                let id = program.id;
                choice(
                    ("chat-program", index),
                    program.name.clone().into(),
                    self.form.program == Some(id),
                    move |_, cx| session.update(cx, |session, cx| session.choose_program(id, cx)),
                    cx,
                )
            });
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(CHAT_PANEL.choice_gap)
            .children(choices)
            .into_any_element()
    }

    fn access(&self, cx: &App) -> AnyElement {
        let choices = ProgramAccess::ALL.into_iter().enumerate();
        let choices = choices.map(|(index, access)| {
            let session = self.session.clone();
            choice(
                ("chat-access", index),
                access_name(access),
                self.form.access == access,
                move |_, cx| {
                    session.update(cx, |session, cx| session.choose_program_access(access, cx));
                },
                cx,
            )
        });
        div()
            .w_full()
            .flex()
            .gap(CHAT_PANEL.choice_gap)
            .children(choices)
            .into_any_element()
    }

    fn folder(&self, cx: &App) -> AnyElement {
        let session = self.session.clone();
        let id = self.card.id;
        let change = link(
            "chat-hand-over-folder",
            kr_i18n::t!("assistant-change-folder"),
            cx,
        )
        .on_click(move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.program_action(ProgramAction::ChooseFolder(id), cx);
            });
            cx.stop_propagation();
        });
        let radius = cx.theme().resolve_radius(cx.theme().radii.button);
        let folder = kr_i18n::t!(
            "assistant-hand-over-folder",
            folder = self.card.folder.as_str()
        );
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(CHAT_PANEL.card_gap)
            .child(note(folder, cx).flex_1().min_w_0().truncate())
            .child(FocusStop::new(change, radius))
            .into_any_element()
    }

    fn commands(&self, program: Option<&AgentProgram>, cx: &App) -> AnyElement {
        let session = self.session.clone();
        let id = self.card.id;
        let stay = command(
            "chat-hand-over-stay",
            kr_i18n::t!("assistant-stay-here"),
            false,
            true,
            move |_, cx| {
                session.update(cx, |session, cx| {
                    session.program_action(ProgramAction::Stay(id), cx);
                });
            },
            cx,
        );
        let start = program.map(|program| {
            let starting = self.card.flags.has(HandOverFlag::Starting);
            let ready = self.session.read(cx).store().hand_over_action().is_some();
            let label = if starting {
                kr_i18n::t!("assistant-hand-over-starting")
            } else {
                kr_i18n::t!("assistant-hand-over", name = program.name.as_str())
            };
            let session = self.session.clone();
            command(
                "chat-hand-over-start",
                label,
                true,
                ready,
                move |_, cx| {
                    session.update(cx, |session, cx| session.hand_over_chat(cx));
                },
                cx,
            )
        });
        div()
            .w_full()
            .flex()
            .gap(CHAT_PANEL.card_buttons_gap)
            .children(start)
            .child(stay)
            .into_any_element()
    }
}

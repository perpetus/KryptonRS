//! The card that asks the user before the assistant, or a program on this
//! computer, goes on.

use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Entity, Role, SharedString, div};
use kr_core::{
    core::ids::AgentRecordId,
    model::agent_requests::{AgentDecision, AgentRequest, AgentRequestFlag, AgentRequestKind},
};
use kr_ui::{ActiveTheme as _, IconRole, tokens::chat_panel::CHAT_PANEL};

use super::parts::{card_heading, command, note, quoted};
use crate::ShellSession;

/// When the card on screen came up. A click that was on its way to something
/// else must not answer it.
#[derive(Default)]
pub(crate) struct RequestShield {
    shown: Option<(AgentRecordId, Instant)>,
}

impl RequestShield {
    /// Follows the request on screen.
    pub(crate) fn follow(&mut self, request: Option<AgentRecordId>) {
        if self.shown.map(|(id, _)| id) != request {
            self.shown = request.map(|id| (id, Instant::now()));
        }
    }

    fn until(&self) -> Option<Instant> {
        let shield = Duration::from_millis(CHAT_PANEL.card_shield_ms);
        self.shown.map(|(_, since)| since + shield)
    }
}

struct Answer {
    id: &'static str,
    label: SharedString,
    decision: AgentDecision,
}

fn answer(id: &'static str, label: SharedString, decision: AgentDecision) -> Answer {
    Answer {
        id,
        label,
        decision,
    }
}

/// The answers, with the one that goes on first.
fn answers(request: &AgentRequest) -> Vec<Answer> {
    let yes = |label| answer("chat-request-yes", label, AgentDecision::AllowOnce);
    let no = |label| answer("chat-request-no", label, AgentDecision::Deny);
    let deny = || no(kr_i18n::t!("assistant-deny"));
    match request.kind {
        AgentRequestKind::Action => vec![yes(kr_i18n::t!("assistant-allow")), deny()],
        AgentRequestKind::Connect => {
            let always = request
                .flags
                .has(AgentRequestFlag::CanAlwaysAllow)
                .then(|| {
                    answer(
                        "chat-request-always",
                        kr_i18n::t!("assistant-allow-always"),
                        AgentDecision::AlwaysAllowSite,
                    )
                });
            [yes(kr_i18n::t!("assistant-allow"))]
                .into_iter()
                .chain(always)
                .chain([deny()])
                .collect()
        }
        AgentRequestKind::TakeOver => vec![
            yes(kr_i18n::t!("assistant-continue")),
            no(kr_i18n::t!("assistant-stop")),
        ],
        AgentRequestKind::FirstContext => vec![
            yes(kr_i18n::t!("assistant-share")),
            no(kr_i18n::t!("assistant-keep-private")),
        ],
        AgentRequestKind::Navigation => {
            let always = request
                .flags
                .has(AgentRequestFlag::CanAlwaysAllow)
                .then(|| {
                    answer(
                        "chat-request-always",
                        kr_i18n::t!("assistant-allow-site"),
                        AgentDecision::AlwaysAllowSite,
                    )
                });
            [yes(kr_i18n::t!("assistant-allow-once"))]
                .into_iter()
                .chain(always)
                .chain([deny()])
                .collect()
        }
        AgentRequestKind::SignedInSite => {
            let in_chat = request
                .flags
                .has(AgentRequestFlag::CanAllowInChat)
                .then(|| {
                    answer(
                        "chat-request-in-chat",
                        kr_i18n::t!("assistant-allow-in-chat"),
                        AgentDecision::AllowSiteInChat,
                    )
                });
            [yes(kr_i18n::t!("assistant-allow-once"))]
                .into_iter()
                .chain(in_chat)
                .chain([deny()])
                .collect()
        }
    }
}

const fn request_icon(kind: AgentRequestKind) -> IconRole {
    match kind {
        AgentRequestKind::Action => IconRole::Shield,
        AgentRequestKind::Navigation => IconRole::Globe,
        AgentRequestKind::TakeOver => IconRole::Person,
        AgentRequestKind::FirstContext => IconRole::Share,
        AgentRequestKind::SignedInSite => IconRole::Lock,
        AgentRequestKind::Connect => IconRole::PlugPuzzle,
    }
}

/// The oldest request, `count` of which wait, on `ground`.
pub(crate) fn render_request(
    ground: Div,
    request: &AgentRequest,
    count: usize,
    shield: &RequestShield,
    session: &Entity<ShellSession>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let answers = answers(request);
    let stacked = answers.len() > 2;
    let until = shield.until();
    let buttons = answers.into_iter().enumerate().map(|(index, answer)| {
        let session = session.clone();
        let id = request.id;
        let button = command(
            answer.id,
            answer.label,
            index == 0,
            true,
            move |_, cx| {
                if until.is_some_and(|until| Instant::now() < until) {
                    return;
                }
                let decision = answer.decision;
                session.update(cx, |session, cx| session.answer_request(id, decision, cx));
            },
            cx,
        );
        // A line of its own keeps a long label whole.
        if stacked {
            div().w_full().flex().child(button).into_any_element()
        } else {
            button
        }
    });
    let heading = card_heading(request_icon(request.kind), request.title.clone().into(), cx).when(
        count > 1,
        |heading| {
            heading.child(
                note(kr_i18n::t!("assistant-request-count", count = count), cx)
                    .w_auto()
                    .flex_none(),
            )
        },
    );
    ground
        .id("chat-request")
        .role(Role::Alert)
        .aria_label(SharedString::from(request.title.clone()))
        .p(CHAT_PANEL.card_padding)
        .flex()
        .flex_col()
        .gap(CHAT_PANEL.card_gap)
        .child(heading)
        .when(!request.detail.is_empty(), |card| {
            card.child(note(request.detail.clone().into(), cx))
        })
        .when(!request.target.is_empty(), |card| {
            card.child(quoted(cx).child(SharedString::from(request.target.clone())))
        })
        .children(preview(request, cx))
        .when(request.flags.has(AgentRequestFlag::UserContent), |card| {
            card.child(
                note(kr_i18n::t!("assistant-others-wrote"), cx).text_color(theme.search.input),
            )
        })
        .child(
            div()
                .w_full()
                .flex()
                .when(stacked, Styled::flex_col)
                .gap(CHAT_PANEL.card_buttons_gap)
                .children(buttons),
        )
        .into_any_element()
}

/// What is shared, or the code that a program shows too.
fn preview(request: &AgentRequest, cx: &App) -> Option<AnyElement> {
    if request.preview.is_empty() {
        return None;
    }
    let theme = cx.theme();
    let text = SharedString::from(request.preview.clone());
    if request.kind == AgentRequestKind::Connect {
        return Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(CHAT_PANEL.choice_gap)
                .child(
                    div()
                        .font_family(theme.typography.shortcut_family.clone())
                        .text_size(theme.scale_font(theme.typography.size * CHAT_PANEL.code_scale))
                        .child(text),
                )
                .child(note(kr_i18n::t!("assistant-same-code"), cx).text_center())
                .into_any_element(),
        );
    }
    Some(
        quoted(cx)
            .id("chat-request-preview")
            .max_h(CHAT_PANEL.preview_height)
            .overflow_y_scroll()
            .child(text)
            .into_any_element(),
    )
}

//! The interface's parts of a chat: its title above the browser's answers, and
//! the question with the cards that wait for the user below them.

mod bottom;
mod chats_menu;
mod composer;
mod edge;
mod hand_over_card;
mod offers;
mod parts;
mod request_card;
mod suggestions;
mod top;

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, StyleRefinement};

pub(crate) use self::request_card::{RequestShield, render_request};
use self::{bottom::ChatBottom, edge::ChatEdge, top::ChatTop};
use crate::{ChatPart, ShellSession};

/// The view of one part, on a surface of its own.
pub(crate) enum ChatView {
    Top(Entity<ChatTop>),
    Bottom(Entity<ChatBottom>),
    Edge(Entity<ChatEdge>),
}

impl ChatView {
    pub(crate) fn new(part: ChatPart, session: &Entity<ShellSession>, cx: &mut App) -> Self {
        match part {
            ChatPart::Top => Self::Top(cx.new(|cx| ChatTop::new(session.clone(), cx))),
            ChatPart::Bottom => Self::Bottom(cx.new(|cx| ChatBottom::new(session.clone(), cx))),
            ChatPart::Edge => Self::Edge(cx.new(|cx| ChatEdge::new(session.clone(), cx))),
        }
    }

    pub(crate) fn render(&self) -> AnyElement {
        let whole = StyleRefinement::default().size_full();
        match self {
            Self::Top(view) => view.clone().cached(whole).into_any_element(),
            Self::Bottom(view) => view.clone().cached(whole).into_any_element(),
            Self::Edge(view) => view.clone().into_any_element(),
        }
    }
}

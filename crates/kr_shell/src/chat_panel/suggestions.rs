//! What to ask next, above the question.

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Role, SharedString, div};
use kr_core::model::agent::{AgentSuggestion, AgentVisual};
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconButton, IconRole, IconSurface, IconView,
    tokens::chat_panel::CHAT_PANEL,
};

use super::parts::{link, note};
use crate::{ShellSession, chrome::tooltip::hover_tooltip};

/// What the search engine suggests at most.
const SEARCHES: usize = 4;

const fn visual_icon(visual: AgentVisual) -> IconRole {
    match visual {
        AgentVisual::StudyCards => IconRole::BookOpen,
        AgentVisual::Quiz => IconRole::Check,
        AgentVisual::Timeline => IconRole::History,
        AgentVisual::Compare => IconRole::Split,
        AgentVisual::Steps | AgentVisual::Facts => IconRole::LayoutRows,
        AgentVisual::Gallery | AgentVisual::Weather => IconRole::Image,
        AgentVisual::Chart => IconRole::Graph,
        AgentVisual::Drawing | AgentVisual::Diagram => IconRole::Edit,
    }
}

pub(super) fn render_suggestions(session: &Entity<ShellSession>, cx: &App) -> Option<AnyElement> {
    let guard = session.read(cx);
    let agent = guard.store().agent();
    if guard.store().chat_panel().suggestions_off() {
        return Some(turned_off(session, cx));
    }
    let typed = guard.store().chat_panel().question();
    let searches: Vec<_> = agent
        .searches_for(&typed.text)
        .take(SEARCHES)
        .enumerate()
        .map(|(index, text)| search_chip(index, text, session, cx))
        .collect();
    if agent.chat.is_none() && !searches.is_empty() {
        let chips = div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(CHAT_PANEL.choice_gap)
            .children(searches);
        return Some(chips.into_any_element());
    }
    let suggestions = agent.suggestions();
    if suggestions.is_empty() || agent.status.live() {
        return None;
    }
    let rows = suggestions
        .iter()
        .enumerate()
        .map(|(index, suggestion)| chip(index, suggestion, session, cx));
    Some(
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(CHAT_PANEL.choice_gap)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(CHAT_PANEL.choice_gap)
                    .children(rows),
            )
            .child(turn_off(session, cx))
            .into_any_element(),
    )
}

/// A question to ask next.
fn chip(
    index: usize,
    suggestion: &AgentSuggestion,
    session: &Entity<ShellSession>,
    cx: &App,
) -> AnyElement {
    let icon = suggestion.visual.map_or(IconRole::Chat, visual_icon);
    let session = session.clone();
    let ask = move |cx: &mut App| {
        session.update(cx, |session, cx| session.send_suggestion(index, cx));
    };
    choice(("chat-suggestion", index), icon, &suggestion.text, ask, cx)
}

/// What the search engine suggests for the words in the field.
fn search_chip(index: usize, text: &str, session: &Entity<ShellSession>, cx: &App) -> AnyElement {
    let session = session.clone();
    let question = text.to_owned();
    let ask = move |cx: &mut App| {
        session.update(cx, |session, cx| {
            session.ask_suggested(&question, cx);
        });
    };
    choice(("chat-search", index), IconRole::Search, text, ask, cx)
}

fn choice(
    id: (&'static str, usize),
    icon: IconRole,
    text: &str,
    ask: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.resolve_radius(CHAT_PANEL.chip_height / 2.0);
    let text = SharedString::from(text.to_owned());
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(text.clone())
        .relative()
        .max_w_full()
        .h(CHAT_PANEL.chip_height)
        .px(CHAT_PANEL.chip_padding)
        .flex()
        .items_center()
        .gap(CHAT_PANEL.card_gap)
        .rounded(radius)
        .border_1()
        .border_color(theme.search.border)
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .pressed(theme.palette.button_pressed),
        )
        .child(
            div().flex_none().child(
                IconView::new(Icon::Role(icon))
                    .size(CHAT_PANEL.chip_icon)
                    .color(theme.accent)
                    .surface(IconSurface::Menu),
            ),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.scale_font(theme.typography.size_small))
                .child(text),
        )
        .on_click(move |_, _, cx| {
            ask(cx);
            cx.stop_propagation();
        });
    FocusStop::new(button, radius).inset().into_any_element()
}

fn turn_off(session: &Entity<ShellSession>, cx: &App) -> AnyElement {
    let label = kr_i18n::t!("assistant-suggestions-turn-off");
    let id = "chat-suggestions-off";
    let turned = session.clone();
    div()
        .id("chat-suggestions-off-tip")
        .flex_none()
        .on_hover(hover_tooltip(&session.downgrade(), id, label.clone()))
        .child(
            IconButton::new(id, IconRole::Close, label)
                .size(CHAT_PANEL.header_button)
                .icon_size(CHAT_PANEL.chip_icon)
                .color(cx.theme().search.description)
                .surface(IconSurface::Menu)
                .tab_stop()
                .on_click(move |_, _, cx| {
                    turned.update(cx, |session, cx| session.turn_suggestions(false, cx));
                    cx.stop_propagation();
                }),
        )
        .into_any_element()
}

/// The way back, right after the user turned the suggestions off.
fn turned_off(session: &Entity<ShellSession>, cx: &App) -> AnyElement {
    let radius = cx.theme().resolve_radius(cx.theme().radii.button);
    let session = session.clone();
    let undo = link("chat-suggestions-undo", kr_i18n::t!("assistant-undo"), cx).on_click(
        move |_, _, cx| {
            session.update(cx, |session, cx| session.turn_suggestions(true, cx));
            cx.stop_propagation();
        },
    );
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(CHAT_PANEL.card_gap)
        .child(note(kr_i18n::t!("assistant-suggestions-off"), cx).flex_1())
        .child(FocusStop::new(undo, radius))
        .into_any_element()
}

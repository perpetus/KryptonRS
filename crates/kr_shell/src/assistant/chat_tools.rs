//! The controls under a question, in the search bar and in the chat: the model
//! that answers, and Send or Stop.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Pixels, Role, SharedString, Stateful, Window, canvas,
    div,
};
use kr_core::{
    model::agent::{AgentAvailability, AgentProvider, AgentSetup},
    state::agent::{AgentState, PickedModel},
};
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconRole, IconSurface, IconView,
    tokens::{chat_bar::CHAT_BAR, engine_menu::ENGINE_MENU},
};

use super::{provider_tile::ProviderTile, setup_text::setup_text};
use crate::{
    ShellHost,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
};

/// What a click on one of the controls does.
pub(crate) type Press = Box<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn pressed(press: Press) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        press(window, cx);
        cx.stop_propagation();
    }
}

/// The button that names the model and opens its menu. `measured` keeps where
/// it is in the window.
pub(crate) fn model_button(
    picked: PickedModel<'_>,
    open: bool,
    measured: Rc<Cell<Bounds<Pixels>>>,
    press: Press,
    cx: &App,
) -> AnyElement {
    let name = model_name(picked.provider, &picked.model.name);
    let text: SharedString = picked.effort.map_or_else(
        || name.clone().into(),
        |effort| format!("{name} · {}", effort.name).into(),
    );
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    let fill = theme.palette.button_pressed;
    let button = div()
        .id("chat-model-button")
        .role(Role::Button)
        .aria_label(kr_i18n::t!(
            "assistant-model-current",
            model = text.as_ref()
        ))
        .aria_expanded(open)
        .relative()
        .min_w_0()
        .h(CHAT_BAR.button_height)
        .px(CHAT_BAR.button_padding)
        .flex()
        .items_center()
        .gap(CHAT_BAR.button_gap)
        .rounded(radius)
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.search.text)
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .base(if open { fill } else { gpui::Rgba::default() })
                .pressed(fill),
        )
        .child(ProviderTile::of(picked.provider).render(CHAT_BAR.page_icon, cx))
        .child(div().truncate().child(text))
        .child(
            div()
                .flex_none()
                .opacity(ENGINE_MENU.chevron_opacity)
                .child(
                    IconView::new(Icon::Role(IconRole::ChevronDown))
                        .size(ENGINE_MENU.chevron_size)
                        .color(theme.search.text)
                        .surface(IconSurface::Menu),
                ),
        )
        .on_click(pressed(press))
        .child(
            canvas(
                move |bounds, window, _| measured.set(window.visual_bounds(bounds)),
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        );
    // A press leaves the keyboard in the field.
    FocusStop::new(button, radius).inset().into_any_element()
}

/// Says why a question can't be sent yet. A provider's own words can be long:
/// the chat has room for them, the search bar for one line.
pub(crate) fn chat_note(agent: &AgentState, one_line: bool, cx: &App) -> Option<AnyElement> {
    let text = match agent.availability {
        AgentAvailability::Installing => Some(agent.progress.map_or_else(
            || kr_i18n::t!("assistant-preparing"),
            |progress| kr_i18n::t!("assistant-installing", progress = progress),
        )),
        AgentAvailability::Unavailable if agent.error.is_empty() => {
            Some(kr_i18n::t!("assistant-unavailable"))
        }
        _ if !agent.error.is_empty() => Some(agent.error.clone().into()),
        _ if agent.awaits_choice() => Some(kr_i18n::t!("assistant-preparing")),
        _ if agent.needs_setup() => Some(setup_note(agent)),
        AgentAvailability::Off | AgentAvailability::Ready | AgentAvailability::Unavailable => None,
    }?;
    let theme = cx.theme();
    Some(
        div()
            .id("chat-note")
            .role(Role::Status)
            .aria_label(text.clone())
            .min_w_0()
            .when(one_line, Styled::truncate)
            .when(!one_line, Styled::max_w_full)
            .text_size(theme.scale_font(theme.typography.size_small))
            .text_color(theme.search.description)
            .child(text)
            .into_any_element(),
    )
}

/// How connecting a provider is going, or what the rows ask for.
fn setup_note(agent: &AgentState) -> SharedString {
    let failed = || {
        let mut providers = agent.providers().iter();
        providers.find(|provider| matches!(provider.setup, AgentSetup::Failed(_)))
    };
    agent
        .connecting()
        .or_else(failed)
        .and_then(setup_text)
        .unwrap_or_else(|| kr_i18n::t!("assistant-choose-provider"))
}

/// The round button at the end of the controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendButton {
    Send {
        ready: bool,
    },
    /// Ends the answer that is on its way.
    Stop,
}

pub(crate) fn send_button(
    kind: SendButton,
    press: Press,
    host: &Rc<dyn ShellHost>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let ready = kind != SendButton::Send { ready: false };
    let radius = CHAT_BAR.send_size / 2.0;
    let (label, icon) = match kind {
        SendButton::Send { .. } => (kr_i18n::t!("assistant-send"), IconRole::ArrowUp),
        SendButton::Stop => (kr_i18n::t!("assistant-stop"), IconRole::StopSquare),
    };
    let button = div()
        .id("chat-send")
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_disabled(!ready)
        .relative()
        .flex_none()
        .size(CHAT_BAR.send_size)
        .rounded(radius)
        .bg(theme.accent)
        .flex()
        .items_center()
        .justify_center()
        .when(!ready, |button| button.opacity(CHAT_BAR.send_idle_opacity))
        .when(ready, |button| {
            button
                .hover(|button| button.opacity(0.9))
                .active(|button| button.opacity(0.8))
                .on_click(pressed(press))
        })
        .child(
            IconView::new(Icon::Role(icon))
                .size(CHAT_BAR.send_glyph)
                .color(theme.accent_ink())
                .surface(IconSurface::Menu),
        );
    FocusStop::new(with_tooltip("chat-send", button, label, host), radius)
        .inset()
        .into_any_element()
}

/// The model's name, with its provider where the name alone says little.
fn model_name(provider: &AgentProvider, model: &str) -> String {
    if model.eq_ignore_ascii_case("default") || model.is_empty() {
        provider.name.clone()
    } else {
        model.to_owned()
    }
}

pub(crate) fn with_tooltip(
    owner: impl Into<ElementId>,
    button: Stateful<Div>,
    label: SharedString,
    host: &Rc<dyn ShellHost>,
) -> Stateful<Div> {
    let owner = owner.into();
    let host = Rc::clone(host);
    button.on_hover(move |&hovered, window, cx| {
        if hovered {
            tooltip_hover(owner.clone(), label.clone(), Rc::clone(&host), window, cx);
        } else {
            tooltip_leave(&owner, cx);
        }
    })
}

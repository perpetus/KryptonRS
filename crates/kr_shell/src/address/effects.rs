//! Outbound [`AddressEffects`], [`AddressFocusEffects`], [`AddressSelectionEffect`],
//! and deferred new-tab automatic-focus validation (`shell.cpp:282-394`,
//! `address_controller.cpp:9-197`, AGENTS deferred revalidation rules).

use std::rc::Rc;

use gpui::{App, Context, WeakEntity};
use kr_core::{
    model::{agent::AgentCommand, containers::ContainerChoice},
    state::store::{
        AddressEffects, AddressFocusEffects, AddressSelectionEffect, AddressSubmitAction,
        AutomaticAddressFocus, FocusAddressPlan, LauncherAction,
    },
};

use crate::ShellSession;

/// Dispatches [`AddressEffects`] produced by a [`Store`] mutation outside the
/// active entity borrow via `cx.defer`.
pub(crate) fn dispatch_address_effects(
    session: &mut ShellSession,
    effects: AddressEffects,
    cx: &mut Context<ShellSession>,
) {
    // Accepting a row closes the bar without asking for a stop, and a closed
    // bar never dictates.
    if effects.stop_dictation || !session.store().command_bar().open {
        session.stop_dictation(cx);
    }
    let has_outbound = effects.cancel_suggestions.is_some()
        || effects.query_suggestions.is_some()
        || !matches!(effects.submit, AddressSubmitAction::None)
        || effects.notify_address_state
        || effects.focus_page;
    if !has_outbound {
        return;
    }

    let browser = Rc::clone(session.browser());
    let state_snapshot = effects.notify_address_state.then(|| {
        let snap = session.store().address_state();
        (
            snap.flags,
            snap.request_id,
            snap.text.to_owned(),
            snap.selection,
            snap.edit_revision,
        )
    });

    cx.defer(move |cx| {
        // Accept before cancelling and before reporting the closed bar: the
        // host drops its suggestion snapshots once it sees the bar closed, so
        // a later accept finds nothing (`shell.cpp:1052-1063`).
        let submit = match effects
            .container
            .map(|choice| browser.choose_container(&choice, cx))
        {
            // Outside its container, the page would get at other site data.
            Some(Err(error)) => {
                log::warn!("containers: the new tab did not open: {error:?}");
                AddressSubmitAction::None
            }
            Some(Ok(())) | None => effects.submit,
        };
        match submit {
            AddressSubmitAction::None => {}
            AddressSubmitAction::Navigate { text, disposition } => {
                browser.navigate(&text, disposition, cx);
            }
            AddressSubmitAction::AcceptSuggestion {
                request,
                index,
                disposition,
            } => {
                browser.accept_suggestion(request, index, disposition, cx);
            }
            AddressSubmitAction::AcceptSuggestionSnapshot {
                request,
                generation,
                index,
                disposition,
            } => {
                browser.accept_suggestion_snapshot(request, generation, index, disposition, cx);
            }
            AddressSubmitAction::ActivateTab(tab) => browser.activate_tab(tab, cx),
            AddressSubmitAction::Ask(request) => {
                browser.assistant_command(AgentCommand::Ask(request), cx);
            }
            AddressSubmitAction::OpenChat(chat) => {
                browser.assistant_command(AgentCommand::Open(chat), cx);
            }
            AddressSubmitAction::Connect(provider) => {
                browser.assistant_command(AgentCommand::Connect(provider), cx);
            }
            AddressSubmitAction::CancelConnect(provider) => {
                browser.assistant_command(AgentCommand::CancelConnect(provider), cx);
            }
        }
        if let Some(request) = effects.cancel_suggestions {
            browser.cancel_suggestions(request, cx);
        }
        if let Some((flags, request, text, selection, edit_revision)) = state_snapshot {
            browser.notify_address_state(flags, request, &text, selection, edit_revision, cx);
        }
        if let Some(query) = effects.query_suggestions {
            browser.query_suggestions(query.request, &query.text, cx);
        }
        if effects.focus_page {
            browser.focus_page(cx);
        }
    });
}

/// Dispatches [`AddressFocusEffects`] produced by [`Store::set_address_focused`].
pub(crate) fn dispatch_focus_effects(
    session: &mut ShellSession,
    effects: AddressFocusEffects,
    cx: &mut Context<ShellSession>,
) {
    if effects.stop_dictation {
        session.stop_dictation(cx);
    }
    if effects.begin_dictation_if_pending {
        session.begin_pending_dictation(cx);
    }
    if !effects.notify_address_state {
        return;
    }

    let browser = Rc::clone(session.browser());
    let state_snapshot = effects.notify_address_state.then(|| {
        let snap = session.store().address_state();
        (
            snap.flags,
            snap.request_id,
            snap.text.to_owned(),
            snap.selection,
            snap.edit_revision,
        )
    });

    cx.defer(move |cx| {
        if let Some((flags, request, text, selection, edit_revision)) = state_snapshot {
            browser.notify_address_state(flags, request, &text, selection, edit_revision, cx);
        }
    });
}

/// Dispatches suggestion selection synchronization produced by
/// [`Store::move_command_selection`].
pub(crate) fn dispatch_selection_effect(
    session: &ShellSession,
    effect: AddressSelectionEffect,
    cx: &mut Context<ShellSession>,
) {
    let Some(target) = effect.select_snapshot else {
        return;
    };
    let browser = Rc::clone(session.browser());
    cx.defer(move |cx| {
        browser.select_suggestion_snapshot(target.request, target.generation, target.index, cx);
    });
}

/// Handles [`ShellSession::focus_address`], queuing a revalidated deferred
/// new-tab open when `FocusAddressPlan::Defer` is returned (`shell.cpp:360-394`,
/// `address_controller.cpp:9-42`).
pub(crate) fn run_focus_address(
    session: &mut ShellSession,
    select_all: bool,
    cx: &mut Context<ShellSession>,
) {
    let supports_snapshots = session.browser().supports_suggestion_snapshots();
    match session
        .store_mut()
        .focus_address(select_all, supports_snapshots)
    {
        FocusAddressPlan::Immediate(effects) => {
            let changes = effects.changes;
            session.apply_address_changes(changes, cx);
            dispatch_address_effects(session, effects, cx);
        }
        FocusAddressPlan::Defer => {
            let input_gen = session.input_generation();
            let Some(pending) = session.store().queue_automatic_address_focus(input_gen) else {
                return;
            };
            let weak = cx.entity().downgrade();
            cx.defer(move |cx| {
                finish_deferred_address_focus(&weak, pending, cx);
            });
        }
    }
}

/// Revalidates `pending` against generation, active tab, and session gates
/// after `set_active_tab` before opening the empty new-tab editor
/// (`address_controller.cpp:25-41`).
fn finish_deferred_address_focus(
    weak: &WeakEntity<ShellSession>,
    pending: AutomaticAddressFocus,
    cx: &mut App,
) {
    drop(weak.update(cx, |session, cx| {
        if !session.presented() {
            return;
        }
        let eligible_gen = Some(session.input_generation());
        let effects = session
            .store_mut()
            .finish_automatic_address_focus(pending, eligible_gen);
        let changes = effects.changes;
        session.apply_address_changes(changes, cx);
        dispatch_address_effects(session, effects, cx);
    }));
}

/// Handles [`ShellSession::open_launcher`] (`shell.cpp:522-546`), for a tab in
/// `container` if the user picked one.
pub(crate) fn run_open_launcher(
    session: &mut ShellSession,
    container: Option<ContainerChoice>,
    cx: &mut Context<ShellSession>,
) {
    let supports_snapshots = session.browser().supports_suggestion_snapshots();
    let outcome = session
        .store_mut()
        .open_launcher(container.clone(), supports_snapshots);
    let changes = outcome.address.changes;
    session.apply_address_changes(changes, cx);
    dispatch_address_effects(session, outcome.address, cx);
    // Agent chat isn't part of this shell, so its fallback opens a new tab.
    if matches!(
        outcome.action,
        LauncherAction::NewTab | LauncherAction::OpenAgentChatOrNewTab
    ) {
        if let Some(choice) = container {
            let browser = Rc::clone(session.browser());
            cx.defer(move |cx| browser.new_tab_in_container(&choice, cx));
        } else {
            session.dispatch(
                kr_core::command::UiCommand::Tabs(kr_core::command::tabs::TabAction::New),
                kr_core::command::CommandOrigin::User,
                cx,
            );
        }
    }
}

//! The recovery chord is matched before declarative shortcuts.

use gpui::{App, EntityId, Global, InputPreference, Keystroke, WeakEntity};
use std::collections::BTreeMap;

use crate::ShellSession;

#[derive(Default)]
struct Input {
    installed: bool,
    sessions: BTreeMap<EntityId, WeakEntity<ShellSession>>,
}

impl Global for Input {}

pub(crate) fn track_session(session: WeakEntity<ShellSession>, cx: &mut App) {
    let state = cx.default_global::<Input>();
    state
        .sessions
        .retain(|_, session| session.upgrade().is_some());
    state.sessions.insert(session.entity_id(), session);
}

pub(crate) fn register_input(cx: &mut App) {
    let state = cx.default_global::<Input>();
    if state.installed {
        return;
    }
    state.installed = true;
    cx.intercept_keystrokes(|event, window, cx| {
        let recovery = recovery_key(&event.keystroke);
        if !recovery
            && (event.input_preference == InputPreference::CharacterInput
                || !event.keystroke.modifiers.control
                || !event.keystroke.modifiers.alt)
        {
            return;
        }
        let session = window
            .context_entity()
            .and_then(|id| cx.global::<Input>().sessions.get(&id))
            .cloned();
        if recovery {
            super::profile::disable_all(cx);
            cx.stop_propagation();
            if let Some(session) = session {
                drop(session.update(cx, ShellSession::announce_plugin_recovery));
            }
        } else if let Some(session) = session
            && session
                .update(cx, |session, cx| {
                    session.handle_plugin_shortcut(&event.keystroke, cx)
                })
                .unwrap_or(false)
        {
            cx.stop_propagation();
        }
    })
    .detach();
}

fn recovery_key(key: &Keystroke) -> bool {
    let modifiers = key.modifiers;
    modifiers.control
        && modifiers.alt
        && modifiers.shift
        && !modifiers.platform
        && key.key.eq_ignore_ascii_case("r")
}

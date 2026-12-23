//! Voice dictation requests between the address field and the browser
//! (`dictation_controller.cpp`).

use std::{num::NonZeroU32, rc::Rc};

use gpui::Context;
use kr_core::state::{dictation::DictationPhase, store::DictationEffects};

use super::ShellSession;

impl ShellSession {
    /// Whether a dictation request is running, so Escape ends it first.
    #[must_use]
    pub(crate) const fn dictation_active(&self) -> bool {
        self.store.dictation().request().is_some()
    }

    /// Handles the address field's microphone.
    pub(crate) fn toggle_dictation(&mut self, cx: &mut Context<Self>) {
        let can_dictate = self.browser.can_dictate();
        let effects = self.store.toggle_dictation(can_dictate);
        self.apply_dictation(effects, cx);
    }

    /// Starts a request that waited for address focus.
    pub(crate) fn begin_pending_dictation(&mut self, cx: &mut Context<Self>) {
        let effects = self.store.begin_pending_dictation();
        self.apply_dictation(effects, cx);
    }

    /// Ends the running request. Calls to the browser made after this one
    /// reach it after the stop.
    pub(crate) fn stop_dictation(&mut self, cx: &mut Context<Self>) {
        let effects = self.store.stop_dictation();
        self.apply_dictation(effects, cx);
    }

    /// Applies the browser's recognised text (`SetDictation`). `error` is
    /// ready-made text the browser shows the user.
    pub fn set_dictation(
        &mut self,
        request: NonZeroU32,
        phase: DictationPhase,
        text: &str,
        error: String,
        cx: &mut Context<Self>,
    ) {
        let effects = self.store.set_dictation(request, phase, text);
        self.apply_dictation(effects, cx);
        if effects.show_error && !error.is_empty() {
            // The bridge already bounds the text, so this can't be refused.
            drop(self.show_notification(error, cx));
        }
    }

    fn apply_dictation(&mut self, effects: DictationEffects, cx: &mut Context<Self>) {
        if effects == DictationEffects::default() {
            return;
        }
        self.apply_changes(effects.changes, cx);
        let browser = Rc::clone(&self.browser);
        let state = effects.notify_address_state.then(|| {
            let state = self.store.address_state();
            (
                state.flags,
                state.request_id,
                state.text.to_owned(),
                state.selection,
                state.edit_revision,
            )
        });
        cx.defer(move |cx| {
            if let Some(request) = effects.cancel_suggestions {
                browser.cancel_suggestions(request, cx);
            }
            if let Some(request) = effects.start {
                browser.start_dictation(request, cx);
            }
            if let Some((flags, request, text, selection, revision)) = state {
                browser.notify_address_state(flags, request, &text, selection, revision, cx);
            }
            if let Some(request) = effects.stop {
                browser.stop_dictation(request, cx);
            }
        });
    }
}

//! Voice dictation into the address field (`dictation_controller.cpp`).

use std::num::NonZeroU32;

use crate::{
    metrics::dictation::{PULSE_FLOOR, PULSE_PER_CHARACTER},
    model::address::{AddressSelection, address_text_length},
    state::{
        dictation::{DictationPhase, DictationState},
        store::{Changes, Dirty, Store},
    },
};

/// Browser calls and view dirtiness after a dictation change.
///
/// The shell cancels suggestions, then starts, then stops, then reports the
/// address state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DictationEffects {
    pub changes: Changes,
    pub cancel_suggestions: Option<NonZeroU32>,
    pub start: Option<NonZeroU32>,
    pub stop: Option<NonZeroU32>,
    pub notify_address_state: bool,
    /// The update belonged to this request and ended it, so its error shows.
    pub show_error: bool,
}

impl Store {
    /// The running dictation request.
    #[must_use]
    pub const fn dictation(&self) -> &DictationState {
        &self.dictation
    }

    /// Stops a running request, or starts one in the focused address field.
    #[must_use]
    pub fn toggle_dictation(&mut self, can_dictate: bool) -> DictationEffects {
        if self.dictation.request().is_some() {
            return self.stop_dictation();
        }
        if !can_dictate || !self.accepts_dictation() {
            return DictationEffects::default();
        }
        self.dictation.arm();
        self.begin_pending_dictation()
    }

    /// Starts listening for a request that waited for address focus.
    #[must_use]
    pub fn begin_pending_dictation(&mut self) -> DictationEffects {
        let Some(request) = self.dictation.request() else {
            return DictationEffects::default();
        };
        if !self.dictation.pending_focus {
            return DictationEffects::default();
        }
        if !self.accepts_dictation() {
            return self.stop_dictation();
        }
        let bar = &mut self.command_bar;
        let (from, to) = (
            bar.selection.start.min(bar.selection.end),
            bar.selection.start.max(bar.selection.end),
        );
        let before = split_utf16(&bar.text, from).0.to_owned();
        let after = split_utf16(&bar.text, to).1.to_owned();
        let cancel_suggestions = bar.browser_request_id();
        if let Some(query) = bar.request_id() {
            let _accepted = bar.set_suggestions(query, Vec::new(), 0);
        }
        let dictation = &mut self.dictation;
        dictation.pending_focus = false;
        dictation.edit_request = bar.request_id();
        dictation.edit_revision = bar.edit_revision;
        dictation.prefix = before;
        dictation.suffix = after;
        dictation.heard = 0;
        DictationEffects {
            changes: Dirty::CommandBar.into(),
            cancel_suggestions,
            start: Some(request),
            ..DictationEffects::default()
        }
    }

    /// Ends the running request.
    #[must_use]
    pub fn stop_dictation(&mut self) -> DictationEffects {
        DictationEffects {
            stop: self.dictation.finish(),
            ..DictationEffects::default()
        }
    }

    /// Applies recognised text for `request`. Replies for an earlier request
    /// change nothing, and an edit made since the request started ends it.
    ///
    /// The text never queries suggestions or navigates.
    #[must_use]
    pub fn set_dictation(
        &mut self,
        request: NonZeroU32,
        phase: DictationPhase,
        text: &str,
    ) -> DictationEffects {
        if self.dictation.request() != Some(request) {
            return DictationEffects::default();
        }
        if !self.accepts_dictation()
            || self.command_bar.request_id() != self.dictation.edit_request
            || self.command_bar.edit_revision != self.dictation.edit_revision
        {
            return self.stop_dictation();
        }
        let mut effects = DictationEffects::default();
        if !text.is_empty() && self.insert_dictated_text(text) {
            effects.changes = Dirty::CommandBar.into();
            effects.notify_address_state = true;
        }
        if phase != DictationPhase::Listening {
            effects.stop = self.dictation.finish();
            effects.show_error = true;
        }
        effects
    }

    fn insert_dictated_text(&mut self, text: &str) -> bool {
        let dictation = &mut self.dictation;
        let Some(heard) = address_text_length(text.as_bytes(), None) else {
            return false;
        };
        let mut value =
            String::with_capacity(dictation.prefix.len() + text.len() + dictation.suffix.len());
        value.push_str(&dictation.prefix);
        value.push_str(text);
        let Some(caret) = address_text_length(value.as_bytes(), None) else {
            return false;
        };
        value.push_str(&dictation.suffix);
        let selection = AddressSelection {
            start: caret,
            end: caret,
            composing: false,
        };
        // Recognised words are the only sign of speech, so newly heard text
        // raises the light, more strongly the more it adds.
        let added = heard.saturating_sub(dictation.heard);
        dictation.heard = heard;
        #[expect(
            clippy::cast_precision_loss,
            reason = "the level saturates after a few characters"
        )]
        let level = PULSE_PER_CHARACTER.mul_add(added as f32, PULSE_FLOOR);
        self.command_bar.set_edit(value, selection, false);
        self.command_bar.note_dictation_voice(level);
        true
    }

    fn accepts_dictation(&self) -> bool {
        self.command_bar.open
            && self.navigation.address_focused()
            && !self.command_bar.selection.composing
    }
}

/// Splits at a UTF-16 offset, before any character the offset falls inside.
fn split_utf16(text: &str, offset: u32) -> (&str, &str) {
    let mut units = 0_usize;
    let limit = offset as usize;
    let at = text
        .char_indices()
        .find(|(_, ch)| {
            units += ch.len_utf16();
            units > limit
        })
        .map_or(text.len(), |(index, _)| index);
    text.split_at(at)
}

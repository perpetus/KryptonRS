use std::num::NonZeroU32;

use crate::model::{
    address::{AddressSelection, address_text_length},
    suggestions::Suggestion,
};

/// Last command-bar suggestion snapshot presented to the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderedCommandBar {
    pub request_id: Option<NonZeroU32>,
    pub generation: u64,
    pub count: usize,
    pub selected: Option<usize>,
}

/// Local command-bar editing state and the accepted browser suggestion batch.
#[derive(Debug)]
pub struct CommandBarState {
    pub open: bool,
    pub pointer_open: bool,
    pub typed: bool,
    pub launcher: bool,
    pub automatic_focus: Option<u64>,
    pub text: String,
    pub select_all: bool,
    pub selection: AddressSelection,
    pub edit_revision: u64,
    pub open_serial: u32,
    request_id: Option<NonZeroU32>,
    next_request: NonZeroU32,
    pub generation: u64,
    suggestions: Vec<Suggestion>,
    selected: Option<usize>,
    rendered: RenderedCommandBar,
    pub voice_serial: u32,
    pub voice_level: f32,
}

impl Default for CommandBarState {
    fn default() -> Self {
        Self {
            open: false,
            pointer_open: false,
            typed: false,
            launcher: false,
            automatic_focus: None,
            text: String::new(),
            select_all: false,
            selection: AddressSelection::default(),
            edit_revision: 0,
            open_serial: 0,
            request_id: None,
            next_request: NonZeroU32::MIN,
            generation: 0,
            suggestions: Vec::new(),
            selected: Some(0),
            rendered: RenderedCommandBar::default(),
            voice_serial: 0,
            voice_level: 0.0,
        }
    }
}

impl CommandBarState {
    /// Opens a new interaction and computes the initial UTF-16 selection.
    pub fn open(&mut self, text: String, select_all: bool, automatic_focus: Option<u64>) {
        self.open = true;
        self.pointer_open = false;
        self.typed = false;
        self.automatic_focus = automatic_focus;
        self.text = text;
        self.select_all = select_all;
        let length = address_text_length(self.text.as_bytes(), None).unwrap_or_default();
        self.selection = AddressSelection {
            start: if select_all { 0 } else { length },
            end: length,
            composing: false,
        };
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.clear_suggestions();
        self.selected = Some(0);
        self.open_serial = self.open_serial.wrapping_add(1);
    }

    /// Marks the current interaction as opened by a pointer.
    pub fn set_pointer_origin(&mut self) {
        if self.open {
            self.pointer_open = true;
        }
    }

    /// Changes which suggestions the command bar should request.
    pub fn set_launcher(&mut self, launcher: bool) {
        self.launcher = launcher;
    }

    /// Records typing for this command bar interaction.
    pub fn mark_typed(&mut self) {
        self.typed = true;
    }

    /// Closes the command bar and stops accepting in-flight replies.
    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.automatic_focus = None;
            self.launcher = false;
            self.clear_suggestions();
        }
    }

    /// Restores or clears the initial select-all hint without disturbing edits.
    pub fn set_select_all(&mut self, select_all: bool) {
        self.select_all = select_all;
    }

    /// Updates the query and issues the next nonzero request identifier.
    #[must_use]
    pub fn set_text(&mut self, text: String) -> NonZeroU32 {
        self.text = text;
        self.select_all = false;
        self.begin_query()
    }

    /// Allocates a suggestion request for the current text and selection.
    #[must_use]
    pub fn begin_query(&mut self) -> NonZeroU32 {
        self.clear_suggestions();
        self.selected = Some(0);
        let request = self.next_request;
        self.next_request = request.checked_add(1).unwrap_or(NonZeroU32::MIN);
        self.request_id = Some(request);
        request
    }

    /// Records the native text and selection separately from suggestion requests.
    pub fn set_edit(&mut self, text: String, selection: AddressSelection, native: bool) {
        self.text = text;
        self.selection = selection;
        self.select_all = false;
        if native {
            self.edit_revision = self.edit_revision.wrapping_add(1);
        }
    }

    /// Records a normalized dictation voice indicator.
    pub fn note_dictation_voice(&mut self, level: f32) {
        self.voice_serial = self.voice_serial.wrapping_add(1);
        self.voice_level = level.clamp(0.0, 1.0);
    }

    /// Accepts only replies for the current, open request.
    pub fn set_suggestions(
        &mut self,
        request: NonZeroU32,
        suggestions: Vec<Suggestion>,
        generation: u64,
    ) -> bool {
        if !self.open || self.request_id != Some(request) {
            return false;
        }
        self.selected = Some(
            suggestions
                .iter()
                .position(|s| s.selected)
                .or_else(|| suggestions.iter().position(|s| s.is_default))
                .unwrap_or(0),
        );
        self.suggestions = suggestions;
        self.generation = generation;
        true
    }

    /// Current suggestion request, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<NonZeroU32> {
        self.request_id
    }

    /// The accepted suggestions in browser order.
    #[must_use]
    pub fn suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }

    /// Selected position when the batch contains it.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
            .filter(|index| *index < self.suggestions.len())
    }

    /// Applies the source's cyclic movement. No selection starts at position -1.
    pub fn move_selection(&mut self, delta: i32) {
        if self.suggestions.is_empty() {
            return;
        }
        self.selected = cyclic_selection(self.selected, self.suggestions.len(), delta);
    }

    /// Selects a row or explicitly clears the selection.
    pub fn set_selection(&mut self, index: Option<usize>) {
        if index.is_none_or(|index| index < self.suggestions.len()) {
            self.selected = index;
        }
    }

    /// Last suggestion snapshot rendered to the command-bar view.
    #[must_use]
    pub const fn rendered(&self) -> RenderedCommandBar {
        self.rendered
    }

    /// Records the presented suggestion batch after command-bar presentation.
    pub fn set_rendered(
        &mut self,
        request_id: Option<NonZeroU32>,
        generation: u64,
        count: usize,
        selected: Option<usize>,
    ) {
        self.rendered = RenderedCommandBar {
            request_id,
            generation,
            count,
            selected,
        };
    }

    /// Updates the rendered selection only when it still matches the rendered snapshot.
    pub fn record_rendered_selection(
        &mut self,
        request_id: Option<NonZeroU32>,
        generation: u64,
        selected: Option<usize>,
    ) {
        if self.rendered.request_id == request_id && self.rendered.generation == generation {
            self.rendered.selected = selected;
        }
    }

    fn clear_suggestions(&mut self) {
        self.request_id = None;
        self.generation = 0;
        self.suggestions.clear();
    }
}

/// Computes the next cyclic index for `delta`, starting from `-1` when `selected` is `None`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "The in-memory item count fits i64 and the remainder is less than that count"
)]
pub fn cyclic_selection(selected: Option<usize>, count: usize, delta: i32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let position = selected.unwrap_or(count - 1);
    let shift = i64::from(delta).rem_euclid(count as i64) as usize;
    let next = position + shift;
    Some(if next >= count { next - count } else { next })
}

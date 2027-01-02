use std::num::NonZeroU32;

use crate::{
    core::geometry::Rect,
    model::{
        address::{AddressKeyword, AddressSelection, address_text_length},
        containers::ContainerChoice,
        navigation::Disposition,
        suggestions::{Suggestion, SuggestionKey},
    },
};

/// What the bar is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarMode {
    /// Addresses and searches, which the browser completes.
    #[default]
    Address,
    /// This window's open tabs.
    TabSearch,
    /// A question to the assistant.
    Chat,
}

impl BarMode {
    /// Whether the browser never hears what is typed.
    #[must_use]
    pub const fn stays_local(self) -> bool {
        !matches!(self, Self::Address)
    }
}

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
    /// The container that the launcher's tab opens in, if the user picked one.
    pub container: Option<ContainerChoice>,
    pub mode: BarMode,
    pub automatic_focus: Option<u64>,
    /// The bar of a page in a split that this field covers, in the browser window.
    pub anchor: Option<Rect>,
    pub text: String,
    /// The site the text is searched on in place of the default engine.
    pub keyword: Option<AddressKeyword>,
    pub select_all: bool,
    pub selection: AddressSelection,
    pub edit_revision: u64,
    /// Rises with every text the browser shows here: the rest of an address it
    /// recognises, or the text of the highlighted row.
    pub browser_edits: u64,
    /// While the browser's text shows, whether nothing had been typed.
    untyped: Option<bool>,
    /// What had been typed before the browser showed its own text.
    typed_text: Option<String>,
    pub open_serial: u32,
    request_id: Option<NonZeroU32>,
    next_request: NonZeroU32,
    pub generation: u64,
    suggestions: Vec<Suggestion>,
    /// The rows that the accepted batch took the place of.
    replaced: Vec<Suggestion>,
    selected: Option<usize>,
    /// The row that stays highlighted while a replacement request runs.
    held_selection: Option<usize>,
    carried_selection: Option<SuggestionKey>,
    suggestion_batch: u64,
    awaiting_first_batch: bool,
    replacements_pending: bool,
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
            container: None,
            mode: BarMode::Address,
            automatic_focus: None,
            anchor: None,
            text: String::new(),
            keyword: None,
            select_all: false,
            selection: AddressSelection::default(),
            edit_revision: 0,
            browser_edits: 0,
            untyped: None,
            typed_text: None,
            open_serial: 0,
            request_id: None,
            next_request: NonZeroU32::MIN,
            generation: 0,
            suggestions: Vec::new(),
            replaced: Vec::new(),
            selected: Some(0),
            held_selection: None,
            carried_selection: None,
            suggestion_batch: 0,
            awaiting_first_batch: false,
            replacements_pending: false,
            rendered: RenderedCommandBar::default(),
            voice_serial: 0,
            voice_level: 0.0,
        }
    }
}

impl CommandBarState {
    /// Where a choice opens. A bar opened for a new tab leaves the current tab alone.
    #[must_use]
    pub const fn disposition(&self, asked: Disposition) -> Disposition {
        if self.launcher && matches!(asked, Disposition::CurrentTab) {
            Disposition::NewTab
        } else {
            asked
        }
    }

    /// Opens a new interaction and computes the initial UTF-16 selection.
    pub fn open(&mut self, text: String, select_all: bool, automatic_focus: Option<u64>) {
        if !self.open {
            self.anchor = None;
        }
        self.open = true;
        self.pointer_open = false;
        self.typed = false;
        self.mode = BarMode::Address;
        self.typed_text = None;
        self.awaiting_first_batch = true;
        self.automatic_focus = automatic_focus;
        self.text = text;
        self.keyword = None;
        self.select_all = select_all;
        let length = address_text_length(self.text.as_bytes(), None).unwrap_or_default();
        self.selection = AddressSelection {
            start: if select_all { 0 } else { length },
            end: length,
            composing: false,
        };
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.untyped = None;
        self.clear_suggestions();
        self.carried_selection = None;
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
        self.container = None;
        if launcher {
            self.anchor = None;
        }
    }

    /// Records typing for this command bar interaction.
    pub fn mark_typed(&mut self) {
        self.typed = true;
    }

    /// Closes the command bar and stops accepting in-flight replies.
    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.anchor = None;
            self.awaiting_first_batch = false;
            self.automatic_focus = None;
            self.launcher = false;
            self.container = None;
            self.mode = BarMode::Address;
            self.keyword = None;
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
        self.untyped = None;
        self.typed_text = None;
        self.select_all = false;
        self.begin_query()
    }

    /// Allocates a suggestion request for the current text and selection.
    #[must_use]
    pub fn begin_query(&mut self) -> NonZeroU32 {
        if let Some(row) = self
            .selected()
            .and_then(|index| self.suggestions.get(index))
        {
            self.carried_selection = Some(SuggestionKey::of(row));
        }
        self.held_selection = self.display_selected();
        self.replacements_pending = true;
        self.generation = 0;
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
        self.untyped = None;
        self.typed_text = None;
        self.select_all = false;
        if native {
            self.edit_revision = self.edit_revision.wrapping_add(1);
        }
    }

    /// Shows text the browser chose. What was typed still owns the rows.
    pub fn show_browser_edit(&mut self, text: String, selection: AddressSelection) {
        let untyped = self.nothing_typed();
        let typed = self
            .typed_text
            .take()
            .unwrap_or_else(|| std::mem::take(&mut self.text));
        self.set_edit(text, selection, false);
        self.untyped = Some(untyped);
        self.typed_text = Some(typed);
        self.browser_edits = self.browser_edits.wrapping_add(1);
    }

    /// Whether the person has typed nothing, whatever the browser shows. A
    /// site before the text was typed too.
    #[must_use]
    pub fn nothing_typed(&self) -> bool {
        self.keyword.is_none() && self.untyped.unwrap_or(self.text.is_empty())
    }

    /// What was typed, whatever the browser shows.
    #[must_use]
    pub fn typed_text(&self) -> &str {
        self.typed_text.as_deref().unwrap_or(&self.text)
    }

    /// Whether the bar holds a question to the assistant.
    #[must_use]
    pub const fn chatting(&self) -> bool {
        self.open && matches!(self.mode, BarMode::Chat)
    }

    /// Whether the browser completed the typed text, and the rest is selected.
    #[must_use]
    pub const fn completed(&self) -> bool {
        self.untyped.is_some() && self.selection.start != self.selection.end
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
        let carried = self.carried_selection.take();
        let previous = self
            .selected()
            .and_then(|index| self.suggestions.get(index))
            .map(SuggestionKey::of)
            .or(carried);
        self.selected = Some(
            previous
                .and_then(|key| {
                    suggestions
                        .iter()
                        .position(|row| SuggestionKey::of(row) == key)
                })
                .or_else(|| suggestions.iter().position(|s| s.selected))
                .or_else(|| suggestions.iter().position(|s| s.is_default))
                .unwrap_or(0),
        );
        self.replaced = std::mem::replace(&mut self.suggestions, suggestions);
        self.awaiting_first_batch = false;
        self.replacements_pending = false;
        self.generation = generation;
        self.suggestion_batch = self.suggestion_batch.wrapping_add(1);
        true
    }

    /// Publishes rows that need no browser reply, keeping the selected row or
    /// starting again at the first.
    pub fn set_local_suggestions(&mut self, suggestions: Vec<Suggestion>, keep_selection: bool) {
        let request = self.begin_query();
        if !keep_selection {
            self.carried_selection = None;
        }
        // Local batches are never older than the rows on screen.
        let _accepted = self.set_suggestions(request, suggestions, 1);
    }

    /// Changes only when the current interaction accepts a result batch.
    #[must_use]
    pub const fn suggestion_batch(&self) -> u64 {
        self.suggestion_batch
    }

    /// Whether typed input is waiting for its first accepted result batch.
    #[must_use]
    pub const fn waiting_for_suggestions(&self) -> bool {
        self.open && self.typed && self.request_id.is_some() && self.awaiting_first_batch
    }

    /// Current suggestion request, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<NonZeroU32> {
        self.request_id
    }

    /// The request the browser knows about. Tab search and chats never reach it.
    #[must_use]
    pub const fn browser_request_id(&self) -> Option<NonZeroU32> {
        if self.mode.stays_local() {
            None
        } else {
            self.request_id
        }
    }

    /// The accepted suggestions in browser order.
    #[must_use]
    pub fn suggestions(&self) -> &[Suggestion] {
        if self.replacements_pending {
            &[]
        } else {
            &self.suggestions
        }
    }

    /// Last accepted rows are retained for paint during a replacement request.
    #[must_use]
    pub fn display_suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }

    /// The rows shown before the last accepted batch, in their order.
    #[must_use]
    pub fn replaced_suggestions(&self) -> &[Suggestion] {
        &self.replaced
    }

    /// Whether a row of the batch that is on screen finishes the typed text.
    #[must_use]
    pub fn completes(&self, generation: u64, index: usize) -> bool {
        let shown = if generation == self.generation {
            &self.suggestions
        } else {
            &self.replaced
        };
        shown.get(index).is_some_and(|row| row.completes)
    }

    /// The highlighted position among the displayed rows. Unlike the
    /// selection, it stays while a replacement request runs.
    #[must_use]
    pub fn display_selected(&self) -> Option<usize> {
        if self.replacements_pending {
            self.held_selection
                .filter(|index| *index < self.suggestions.len())
        } else {
            self.selected()
        }
    }

    /// Selected position when the batch contains it.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
            .filter(|index| *index < self.suggestions().len())
    }

    /// Applies the source's cyclic movement. No selection starts at position -1.
    pub fn move_selection(&mut self, delta: i32) {
        let count = self.suggestions().len();
        if count != 0 {
            self.selected = cyclic_selection(self.selected, count, delta);
        }
    }

    /// Selects a row or explicitly clears the selection.
    pub fn set_selection(&mut self, index: Option<usize>) {
        if index.is_none_or(|index| index < self.suggestions().len()) {
            self.selected = index;
            if index.is_none() {
                self.held_selection = None;
            }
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
        self.replaced.clear();
        self.held_selection = None;
        self.replacements_pending = false;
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

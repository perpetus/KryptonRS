//! Reusable single-line text input entity with full GPUI [`EntityInputHandler`]
//! (IME / TSF), undo/redo, word editing, Windows spell-check squiggles,
//! proofing context-menu model, and AccessKit value/selection exposure
//! (ported from `search_input_style.cpp:10-53`, `TextBoxBase.cpp:5531-5647`,
//! and `HWRenderTarget.cpp:1157-1183`).
//!
//! # TSF & IME contract (`docs/embed-tsf.md`)
//! - Implements the full UTF-16 [`EntityInputHandler`] range API
//!   (`text_for_range`, `selected_text_range` preserving selection direction,
//!   `set_selected_text_range`, `text_length_utf16`, `text_input_editable_range`,
//!   `marked_text_range`, `unmark_text`, `replace_text_in_range`,
//!   `replace_and_mark_text_in_range`, `bounds_for_range`,
//!   `selection_bounds_for_range`, `character_index_for_point`, `paste`,
//!   `accepts_text_input`, `text_input_configuration`).
//! - Never forces a frame from `bounds_for_range` or `character_index_for_point`:
//!   queries read only the cached layout matching the current text revision and
//!   return `None` while layout is pending.
//! - Exposes independent [`TextInputPolicy`] flags (`spell_check`,
//!   `text_prediction`, and [`TextInputScope`]) per field, matching KryptonUI's
//!   exact WinUI `TextBox` / `AutoSuggestBox` / `NumberBox` matrix.
//! - Runs spell checks off the UI thread via [`crate::spell_checker`] once per
//!   edit (no timers, no polling).

mod caret;
mod multiline;
mod prose;

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontWeight, GlobalElementId,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Rgba, Role, ShapedLine, SharedString,
    Style, Subscription, Task, TextAlign, TextInputAction, TextInputConfiguration,
    TextInputPurpose, TextRun, UTF16Selection, UnderlineStyle, Window, WindowId, accesskit, canvas,
    div, fill, point, px, relative, size,
};

pub use self::prose::{prose_line_count, prose_line_height};
use self::{
    caret::{Caret, CaretLink, Stop},
    multiline::Multiline,
    prose::{LineMove, ProseCache},
};
use crate::clipboard;
use crate::spell_check::{
    SPELL_SQUIGGLE_COLOR, SPELL_SUGGESTION_MAX_COUNT, SpellError, SpellErrorKind, spell_checker,
};
use crate::tokens::search::OVERLAY;
use crate::{ActiveTheme as _, Theme};

/// Maximum undo history entries retained per input field.
const MAX_UNDO_DEPTH: usize = 64;

/// Visual preset matching `StyleBareInput` and `StyleSearchInput` in
/// `search_input_style.cpp:10-53`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextInputVariant {
    /// Transparent borderless field using chrome ink (`StyleBareInput`).
    #[default]
    Bare,
    /// Borderless inline tab or folder title editor.
    InlineRename,
    /// Search/address bar field using search palette and medium weight
    /// (`StyleSearchInput`, `SearchInputPadding`, `SearchInputFontSize`).
    Search { attached: bool },
    /// Search field whose surrounding command row supplies the insets.
    CommandBar { attached: bool },
}

/// Semantic input scope exposed to platform text services (TSF `ITfInputScope`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextInputScope {
    /// Standard free-form text (`IS_DEFAULT`).
    #[default]
    Default,
    /// Numeric field (`IS_NUMBER`, e.g., Live Folder `NumberBox`es).
    Number,
    /// URL/address entry (`IS_URL`).
    Url,
    /// Search query entry (`IS_SEARCH`).
    Search,
}

/// Independent per-field typing assistance policy (`docs/embed-tsf.md:37-55`).
///
/// Separate from [`TextInputVariant`] because fields such as inline tab rename
/// disable spell check while keeping text prediction enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextInputPolicy {
    pub spell_check: bool,
    pub text_prediction: bool,
    pub scope: TextInputScope,
}

impl Default for TextInputPolicy {
    /// WinUI `CTextBoxBase` default: spell check and prediction both enabled.
    fn default() -> Self {
        Self {
            spell_check: true,
            text_prediction: true,
            scope: TextInputScope::Default,
        }
    }
}

impl TextInputPolicy {
    /// Policy for the command bar (`StyleSearchInput`) and sidebar Space
    /// creation name (`StyleBareInput`): both spell check and prediction off.
    #[must_use]
    pub const fn search_or_command() -> Self {
        Self {
            spell_check: false,
            text_prediction: false,
            scope: TextInputScope::Search,
        }
    }

    /// Policy for inline tab rename (`tab_list.cpp:125-132`): spell check off,
    /// text prediction on.
    #[must_use]
    pub const fn inline_rename() -> Self {
        Self {
            spell_check: false,
            text_prediction: true,
            scope: TextInputScope::Default,
        }
    }

    /// Policy for numeric fields (`live_folder_editor.cpp:66` `NumberBox`es):
    /// numeric input scope with both spell check and prediction off.
    #[must_use]
    pub const fn numeric() -> Self {
        Self {
            spell_check: false,
            text_prediction: false,
            scope: TextInputScope::Number,
        }
    }
}

/// One typed entry in a text input's right-click proofing / editing context menu
/// (`TextBoxBase.cpp:5531-5647`, `Microsoft.UI.Xaml.Common.rc:435-443`).
///
/// `kr_ui` emits typed variants (zero hardcoded text); callers in `kr_shell`
/// resolve labels from `assets/i18n/en-US/menu.ftl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputContextItem {
    /// Replace a misspelled word with one of up to 3 OS suggestions.
    ReplaceSpelling {
        range: Range<usize>,
        replacement: SharedString,
    },
    /// Add the misspelled word to the user's OS dictionary (`Add to dictionary`).
    AddToDictionary {
        word: SharedString,
    },
    /// Ignore the flagged word for this session (`Ignore`).
    IgnoreWord {
        word: SharedString,
    },
    /// Delete a repeated word (`Delete repeated word`).
    DeleteRepeated {
        range: Range<usize>,
    },
    /// Separator between proofing items and standard editing commands.
    Separator,
    Cut {
        enabled: bool,
    },
    Copy {
        enabled: bool,
    },
    Paste {
        enabled: bool,
    },
    #[doc = "Undoes the last edit."]
    Undo,
    #[doc = "Reapplies the last undone edit."]
    Redo,
    SelectAll {
        enabled: bool,
    },
}

/// Snapshot emitted to a host context-menu callback on right-click.
#[derive(Clone, Debug)]
pub struct TextInputContextMenu {
    pub position: Point<Pixels>,
    pub items: Vec<TextInputContextItem>,
}

type TextCallback = Box<dyn Fn(&str, &mut Window, &mut Context<TextInput>) + 'static>;
type ContextMenuCallback =
    Box<dyn Fn(TextInputContextMenu, &mut Window, &mut Context<TextInput>) + 'static>;

#[derive(Clone)]
struct UndoEntry {
    value: String,
    selection: Range<usize>,
    selection_reversed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    InsertChar,
    Other,
}

struct CachedInputLayout {
    text: SharedString,
    bounds: Bounds<Pixels>,
    scale: f32,
    scroll_x: Pixels,
    shaped: ShapedLine,
}

/// Reusable single-line text input entity.
pub struct TextInput {
    id: ElementId,
    focus_handle: FocusHandle,
    value: String,
    placeholder: SharedString,
    label: SharedString,
    label_provider: Option<fn() -> SharedString>,
    variant: TextInputVariant,
    policy: TextInputPolicy,
    read_only: bool,
    ink_override: Option<Rgba>,
    placeholder_override: Option<Rgba>,
    /// Active selection in UTF-8 byte offsets (`start <= end`).
    selection: Range<usize>,
    /// Whether the active caret sits at `selection.start` (`true`) or `selection.end` (`false`).
    selection_reversed: bool,
    /// Where a completion begins. It counts only while it is selected.
    completion: Option<usize>,
    /// Provisional IME composition range in UTF-8 byte offsets.
    marked_range: Option<Range<usize>>,
    /// `set_value` replaced the text, and native text services haven't heard of it.
    value_replaced: bool,
    /// Dragging pointer selection.
    dragging: bool,
    activation_subscription: Option<(WindowId, Subscription)>,
    /// Undo / redo history stacks.
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    last_edit_kind: Option<EditKind>,
    /// Latest off-thread spell-check findings matching `value`.
    spell_errors: Vec<SpellError>,
    spell_revision: u64,
    spell_task: Option<Task<()>>,
    /// Cached layout geometry for pointer hit-testing and TSF `bounds_for_range`
    /// (mutated inside paint without notifying GPUI or writing globals).
    last_layout: Rc<RefCell<Option<CachedInputLayout>>>,
    code_layout: Rc<RefCell<Option<multiline::CodeLayout>>>,
    first_code_line: Cell<usize>,
    last_code_caret: Cell<(usize, usize)>,
    /// What of the wheel hasn't made a whole line yet, in lines.
    code_scroll_rest: Cell<f32>,
    multiline: Option<Multiline>,
    prose: ProseCache,
    /// Cached horizontal scroll offset to keep the caret in view.
    scroll_x: Rc<RefCell<Pixels>>,
    caret_link: CaretLink,
    caret_view: Entity<Caret>,
    on_change: Option<TextCallback>,
    on_submit: Option<TextCallback>,
    on_cancel: Option<TextCallback>,
    on_context_menu: Option<ContextMenuCallback>,
    context_menu_serial: u64,
}

impl TextInput {
    /// Creates a new single-line text input with a dedicated [`FocusHandle`].
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let caret_link = CaretLink::default();
        let field = cx.weak_entity();
        let caret_view = cx.new(|_| Caret::new(field, caret_link.clone()));
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            value: String::new(),
            placeholder: SharedString::default(),
            label: label.into(),
            label_provider: None,
            variant: TextInputVariant::Bare,
            policy: TextInputPolicy::default(),
            read_only: false,
            ink_override: None,
            placeholder_override: None,
            selection: 0..0,
            selection_reversed: false,
            completion: None,
            marked_range: None,
            value_replaced: false,
            dragging: false,
            activation_subscription: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_kind: None,
            spell_errors: Vec::new(),
            spell_revision: 0,
            spell_task: None,
            last_layout: Rc::new(RefCell::new(None)),
            code_layout: Rc::default(),
            first_code_line: Cell::default(),
            last_code_caret: Cell::default(),
            code_scroll_rest: Cell::default(),
            multiline: None,
            prose: ProseCache::default(),
            scroll_x: Rc::new(RefCell::new(px(0.0))),
            caret_link,
            caret_view,
            on_change: None,
            on_submit: None,
            on_cancel: None,
            on_context_menu: None,
            context_menu_serial: 0,
        }
    }

    /// Sets the visual preset (`Bare` or `Search { attached }`).
    pub fn set_variant(&mut self, variant: TextInputVariant, cx: &mut Context<Self>) {
        if self.variant != variant {
            self.variant = variant;
            cx.notify();
        }
    }

    /// Sets the independent per-field spell-check, prediction, and input-scope
    /// policy (`docs/embed-tsf.md:37-55`).
    pub fn set_policy(&mut self, policy: TextInputPolicy, cx: &mut Context<Self>) {
        if self.policy == policy {
            return;
        }
        let spell_changed = self.policy.spell_check != policy.spell_check;
        self.policy = policy;
        if spell_changed {
            if policy.spell_check {
                self.schedule_spell_check(cx);
            } else {
                self.clear_spell_errors();
            }
        }
        cx.notify();
    }

    /// Returns the active per-field typing assistance policy.
    #[must_use]
    pub const fn policy(&self) -> TextInputPolicy {
        self.policy
    }

    /// Sets whether the input is read-only.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.read_only = read_only;
            cx.notify();
        }
    }

    /// Sets the localized placeholder text (resolved from Fluent by the caller).
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let next = placeholder.into();
        if self.placeholder != next {
            self.placeholder = next;
            cx.notify();
        }
    }

    /// Updates the localized accessible name (`aria_label`).
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = label.into();
        if self.label != next {
            self.label = next;
            cx.notify();
        }
    }

    /// Resolves the accessible field label from the current locale during rendering.
    pub fn set_label_provider(&mut self, provider: fn() -> SharedString, cx: &mut Context<Self>) {
        self.label_provider = Some(provider);
        cx.notify();
    }

    /// Enables newline-preserving editing in a finite, vertically scrollable field.
    pub fn set_multiline_height(&mut self, height: Pixels, cx: &mut Context<Self>) {
        self.multiline = Some(Multiline::Code { height });
        cx.notify();
    }

    /// Overrides the text and placeholder ink colours (for example when using
    /// a workspace-tinted or custom palette).
    pub fn set_ink(
        &mut self,
        ink: Option<Rgba>,
        placeholder: Option<Rgba>,
        cx: &mut Context<Self>,
    ) {
        if self.ink_override != ink || self.placeholder_override != placeholder {
            self.ink_override = ink;
            self.placeholder_override = placeholder;
            cx.notify();
        }
    }

    /// Replaces the field's text programmatically and places the caret at the end.
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        let next = value.into();
        if self.value == next {
            return;
        }
        let end = next.len();
        self.value = next;
        self.selection = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.value_replaced = true;
        self.caret_link.jump();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit_kind = None;
        self.schedule_spell_check(cx);
        cx.notify();
    }

    /// Programmatically replaces text and immediately notifies native text
    /// services (TSF/IME) through `window`.
    pub fn set_value_notifying(
        &mut self,
        value: impl Into<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let next = value.into();
        if self.value == next {
            return;
        }
        self.set_value(next, cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
    }

    /// Shows text the field's owner chose while the person types: a completion,
    /// selected after what was typed, or another suggestion. Undo skips it.
    pub fn replace_shown(
        &mut self,
        value: String,
        selection_utf16: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let replaced = self.value != value;
        if replaced {
            self.value = value;
            self.marked_range = None;
            self.caret_link.jump();
            self.schedule_spell_check(cx);
            window.notify_text_input_changed(&self.focus_handle);
        }
        let selection = self.range_from_utf16(&selection_utf16);
        if !replaced && self.selection == selection {
            return;
        }
        // The caret stays with the typed text, so Shift and the arrow keys take
        // the completion a letter at a time.
        self.selection_reversed =
            0 < selection.start && !selection.is_empty() && selection.end == self.value.len();
        self.selection = selection;
        self.completion = self.selection_reversed.then_some(self.selection.start);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// Where the typed text ends while a completion follows it, selected.
    fn completion_start(&self) -> Option<usize> {
        self.completion
            .filter(|start| self.selection == (*start..self.value.len()))
    }

    /// The text and selection to come back to, without a completion.
    fn undo_entry(&self) -> UndoEntry {
        self.completion_start().map_or_else(
            || UndoEntry {
                value: self.value.clone(),
                selection: self.selection.clone(),
                selection_reversed: self.selection_reversed,
            },
            |typed| UndoEntry {
                value: self.value.get(..typed).unwrap_or_default().to_owned(),
                selection: typed..typed,
                selection_reversed: false,
            },
        )
    }

    /// Returns the current text value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Whether an input method is still composing text here, so that it, and
    /// not the field's owner, gets the keys.
    #[must_use]
    pub const fn is_composing(&self) -> bool {
        self.marked_range.is_some()
    }

    /// Returns the current spelling errors (in UTF-8 byte ranges).
    #[must_use]
    pub fn spell_errors(&self) -> &[SpellError] {
        &self.spell_errors
    }

    /// Returns the current selection range in UTF-16 code units.
    #[must_use]
    pub fn selection_utf16(&self) -> Range<usize> {
        self.range_to_utf16(&self.selection)
    }

    /// Selects all text in the field and notifies text services when `window` is
    /// provided.
    pub fn select_all(&mut self, window: Option<&Window>, cx: &mut Context<Self>) {
        let end = self.value.len();
        self.selection = 0..end;
        self.selection_reversed = false;
        if let Some(window) = window {
            window.notify_text_selection_changed(&self.focus_handle);
        }
        cx.notify();
    }

    /// Registers a callback fired whenever the user edits the text.
    pub fn on_change(
        &mut self,
        callback: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.on_change = Some(Box::new(callback));
    }

    /// Registers a callback fired when the user presses Enter.
    pub fn on_submit(
        &mut self,
        callback: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.on_submit = Some(Box::new(callback));
    }

    /// Registers a callback fired when the user presses Escape.
    pub fn on_cancel(
        &mut self,
        callback: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.on_cancel = Some(Box::new(callback));
    }

    /// Registers a callback invoked when the user right-clicks inside the field,
    /// carrying the WinUI-ordered proofing + Cut/Copy/Paste/Select All menu items.
    pub fn on_context_menu(
        &mut self,
        callback: impl Fn(TextInputContextMenu, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.on_context_menu = Some(Box::new(callback));
    }

    /// Executes an item chosen from [`TextInputContextMenu`].
    pub fn apply_context_item(
        &mut self,
        item: TextInputContextItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match item {
            TextInputContextItem::ReplaceSpelling { range, replacement } => {
                if !self.read_only && range.end <= self.value.len() {
                    let utf16 = self.range_to_utf16(&range);
                    self.replace_text_in_range(Some(utf16), replacement.as_ref(), window, cx);
                }
            }
            TextInputContextItem::DeleteRepeated { range } => {
                if !self.read_only && range.end <= self.value.len() {
                    let utf16 = self.range_to_utf16(&range);
                    self.replace_text_in_range(Some(utf16), "", window, cx);
                }
            }
            TextInputContextItem::AddToDictionary { word } => {
                if let Some(checker) = spell_checker(cx) {
                    let bg = cx.background_executor().clone();
                    let weak = cx.entity().downgrade();
                    cx.spawn(async move |_, cx| {
                        bg.spawn(async move { checker.add_to_dictionary(word.as_ref()) })
                            .await;
                        drop(weak.update(cx, Self::schedule_spell_check));
                    })
                    .detach();
                }
            }
            TextInputContextItem::IgnoreWord { word } => {
                if let Some(checker) = spell_checker(cx) {
                    let bg = cx.background_executor().clone();
                    let weak = cx.entity().downgrade();
                    cx.spawn(async move |_, cx| {
                        bg.spawn(async move { checker.ignore_word(word.as_ref()) })
                            .await;
                        drop(weak.update(cx, Self::schedule_spell_check));
                    })
                    .detach();
                }
            }
            TextInputContextItem::Cut { enabled: true } => self.cut(window, cx),
            TextInputContextItem::Copy { enabled: true } => self.copy(cx),
            TextInputContextItem::Paste { enabled: true } => self.paste_from_clipboard(window, cx),
            TextInputContextItem::Undo => self.undo(window, cx),
            TextInputContextItem::Redo => self.redo(window, cx),
            TextInputContextItem::SelectAll { enabled: true } => {
                self.select_all(Some(window), cx);
            }
            TextInputContextItem::Separator
            | TextInputContextItem::Cut { enabled: false }
            | TextInputContextItem::Copy { enabled: false }
            | TextInputContextItem::Paste { enabled: false }
            | TextInputContextItem::SelectAll { enabled: false } => {}
        }
    }

    const fn caret(&self) -> usize {
        if self.selection_reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    const fn anchor(&self) -> usize {
        if self.selection_reversed {
            self.selection.end
        } else {
            self.selection.start
        }
    }

    fn clear_spell_errors(&mut self) {
        self.spell_revision = self.spell_revision.wrapping_add(1);
        self.spell_task = None;
        self.spell_errors.clear();
    }

    /// Runs spell check off the UI thread once per edit (`TextInputPolicy::spell_check`).
    fn schedule_spell_check(&mut self, cx: &mut Context<Self>) {
        self.spell_revision = self.spell_revision.wrapping_add(1);
        self.spell_task = None;

        if !self.policy.spell_check
            || self.policy.scope == TextInputScope::Number
            || self.value.is_empty()
            || self.marked_range.is_some()
        {
            self.spell_errors.clear();
            return;
        }

        let Some(checker) = spell_checker(cx) else {
            self.spell_errors.clear();
            return;
        };

        let revision = self.spell_revision;
        let text = self.value.clone();
        let bg = cx.background_executor().clone();
        let weak = cx.entity().downgrade();
        self.spell_task = Some(cx.spawn(async move |_, cx| {
            let errors = bg.spawn(async move { checker.check(&text) }).await;
            drop(weak.update(cx, |this, cx| {
                if this.spell_revision != revision {
                    return;
                }
                if this.spell_errors != errors {
                    this.spell_errors = errors;
                    cx.notify();
                }
            }));
        }));
    }

    fn push_undo(&mut self, kind: EditKind) {
        if kind == EditKind::InsertChar && self.last_edit_kind == Some(EditKind::InsertChar) {
            return;
        }
        self.last_edit_kind = Some(kind);
        self.redo_stack.clear();
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.undo_entry());
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(prev) = self.undo_stack.pop() else {
            return;
        };
        self.redo_stack.push(self.undo_entry());
        self.value = prev.value;
        self.selection = prev.selection;
        self.selection_reversed = prev.selection_reversed;
        self.marked_range = None;
        self.last_edit_kind = None;
        self.schedule_spell_check(cx);
        self.fire_on_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(next) = self.redo_stack.pop() else {
            return;
        };
        self.undo_stack.push(self.undo_entry());
        self.value = next.value;
        self.selection = next.selection;
        self.selection_reversed = next.selection_reversed;
        self.marked_range = None;
        self.last_edit_kind = None;
        self.schedule_spell_check(cx);
        self.fire_on_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// Keeps native text services in step with changes made without a window:
    /// a field that lost focus keeps what was being composed as plain text, and
    /// a focused one reports a value the app set.
    fn settle_native_text(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) && self.marked_range.take().is_some() {
            self.schedule_spell_check(cx);
        }
        if std::mem::take(&mut self.value_replaced) {
            window.notify_text_input_changed(&self.focus_handle);
        }
    }

    fn fire_on_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(callback) = self.on_change.take() {
            callback(&self.value, window, cx);
            if self.on_change.is_none() {
                self.on_change = Some(callback);
            }
        }
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        self.value
            .get(..clamped)
            .and_then(|head| head.char_indices().next_back())
            .map_or(0, |(pos, _)| pos)
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        self.value
            .get(clamped..)
            .and_then(|tail| tail.chars().next())
            .map_or(self.value.len(), |ch| clamped + ch.len_utf8())
    }

    fn prev_word_boundary(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        let Some(head) = self.value.get(..clamped) else {
            return 0;
        };
        let mut iter = head.char_indices().rev().peekable();
        // Skip trailing whitespace / punctuation before the word.
        while let Some(&(_, ch)) = iter.peek() {
            if is_word_char(ch) {
                break;
            }
            iter.next();
        }
        let mut start = 0;
        for (pos, ch) in iter {
            if is_word_char(ch) {
                start = pos;
            } else {
                return start;
            }
        }
        start
    }

    fn next_word_boundary(&self, idx: usize) -> usize {
        let clamped = idx.min(self.value.len());
        let Some(tail) = self.value.get(clamped..) else {
            return self.value.len();
        };
        let mut iter = tail.char_indices().peekable();
        // Skip current word characters.
        while let Some(&(_, ch)) = iter.peek() {
            if is_word_char(ch) {
                iter.next();
            } else {
                break;
            }
        }
        // Skip separator characters to land at the start of the next word.
        while let Some(&(rel, ch)) = iter.peek() {
            if is_word_char(ch) {
                return clamped + rel;
            }
            iter.next();
        }
        self.value.len()
    }

    fn word_range_at(&self, idx: usize) -> Range<usize> {
        let clamped = idx.min(self.value.len());
        let target_is_word = self
            .value
            .get(clamped..)
            .and_then(|s| s.chars().next())
            .or_else(|| {
                self.value
                    .get(..clamped)
                    .and_then(|s| s.chars().next_back())
            })
            .is_some_and(is_word_char);

        let mut start = clamped;
        if let Some(head) = self.value.get(..clamped) {
            for (pos, ch) in head.char_indices().rev() {
                if is_word_char(ch) == target_is_word {
                    start = pos;
                } else {
                    break;
                }
            }
        }
        let mut end = clamped;
        if let Some(tail) = self.value.get(clamped..) {
            for (rel, ch) in tail.char_indices() {
                if is_word_char(ch) == target_is_word {
                    end = clamped + rel + ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        start..end
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.value.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.value.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        let start = self.offset_from_utf16(range_utf16.start);
        let end = self.offset_from_utf16(range_utf16.end);
        start.min(end)..start.max(end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn move_caret(&mut self, target: usize, extend: bool, window: &Window) {
        let target = target.min(self.value.len());
        if extend {
            let anchor = self.anchor();
            if target < anchor {
                self.selection = target..anchor;
                self.selection_reversed = true;
            } else {
                self.selection = anchor..target;
                self.selection_reversed = false;
            }
        } else {
            self.selection = target..target;
            self.selection_reversed = false;
        }
        self.last_edit_kind = None;
        window.notify_text_selection_changed(&self.focus_handle);
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(selected) = self.value.get(self.selection.clone())
            && !selected.is_empty()
        {
            clipboard::write_text(selected.to_owned(), cx);
        }
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if let Some(selected) = self.value.get(self.selection.clone())
            && !selected.is_empty()
        {
            clipboard::write_text(selected.to_owned(), cx);
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if let Some(host) = clipboard::host(cx) {
            let text = host.read_text();
            let had_focus = self.focus_handle.is_focused(window);
            cx.spawn_in(window, async move |field, cx| {
                let Some(text) = text.await else {
                    return;
                };
                drop(field.update_in(cx, |field, window, cx| {
                    // The person may have gone on to another field by now.
                    let left = had_focus && !field.focus_handle.is_focused(window);
                    if !field.read_only && !left {
                        field.replace_text_in_range(None, &text, window, cx);
                    }
                }));
            })
            .detach();
        } else if let Some(item) = cx.read_from_clipboard()
            && let Some(text) = item.text()
        {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let ctrl = mods.control || mods.secondary(cx);

        if ctrl && !mods.alt {
            match key {
                "a" => {
                    self.select_all(Some(window), cx);
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    self.copy(cx);
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    self.cut(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_from_clipboard(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "z" if mods.shift => {
                    self.redo(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "z" => {
                    self.undo(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "y" => {
                    self.redo(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    let target = self.prev_word_boundary(self.caret());
                    self.move_caret(target, mods.shift, window);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    let target = self.next_word_boundary(self.caret());
                    self.move_caret(target, mods.shift, window);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "backspace" => {
                    if !self.read_only {
                        if self.selection.is_empty() {
                            let prev = self.prev_word_boundary(self.caret());
                            if prev < self.selection.start {
                                self.selection = prev..self.selection.start;
                                self.replace_text_in_range(None, "", window, cx);
                            }
                        } else {
                            self.replace_text_in_range(None, "", window, cx);
                        }
                        cx.stop_propagation();
                    }
                    return;
                }
                "delete" => {
                    if !self.read_only {
                        if self.selection.is_empty() {
                            let next = self.next_word_boundary(self.caret());
                            if next > self.selection.end {
                                self.selection = self.selection.end..next;
                                self.replace_text_in_range(None, "", window, cx);
                            }
                        } else {
                            self.replace_text_in_range(None, "", window, cx);
                        }
                        cx.stop_propagation();
                    }
                    return;
                }
                _ => return,
            }
        }

        match key {
            "enter"
                if (matches!(self.multiline, Some(Multiline::Code { .. }))
                    || self.multiline == Some(Multiline::Prose) && mods.shift)
                    && self.marked_range.is_none()
                    && !self.read_only =>
            {
                self.replace_text_in_range(None, "\n", window, cx);
                cx.stop_propagation();
            }
            "enter" if self.marked_range.is_none() => {
                if let Some(callback) = self.on_submit.take() {
                    callback(&self.value, window, cx);
                    if self.on_submit.is_none() {
                        self.on_submit = Some(callback);
                    }
                    cx.stop_propagation();
                }
            }
            "escape" if self.marked_range.is_none() => {
                if let Some(callback) = self.on_cancel.take() {
                    callback(&self.value, window, cx);
                    if self.on_cancel.is_none() {
                        self.on_cancel = Some(callback);
                    }
                    cx.stop_propagation();
                }
            }
            "left" => {
                let target = if !mods.shift && !self.selection.is_empty() {
                    self.selection.start
                } else {
                    self.prev_char_boundary(self.caret())
                };
                self.move_caret(target, mods.shift, window);
                cx.notify();
                cx.stop_propagation();
            }
            "right" => {
                let target = if !mods.shift && !self.selection.is_empty() {
                    self.selection.end
                } else {
                    self.next_char_boundary(self.caret())
                };
                self.move_caret(target, mods.shift, window);
                cx.notify();
                cx.stop_propagation();
            }
            "home" => {
                let target = match self.multiline {
                    Some(Multiline::Code { .. }) => {
                        multiline::line_bounds(&self.value, self.caret()).start
                    }
                    Some(Multiline::Prose) => self.line_target(LineMove::Start, window),
                    None => 0,
                };
                self.move_caret(target, mods.shift, window);
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                let target = match self.multiline {
                    Some(Multiline::Code { .. }) => {
                        multiline::line_bounds(&self.value, self.caret()).end
                    }
                    Some(Multiline::Prose) => self.line_target(LineMove::End, window),
                    None => self.value.len(),
                };
                self.move_caret(target, mods.shift, window);
                cx.notify();
                cx.stop_propagation();
            }
            "up" | "down" if self.multiline.is_some() => {
                let target = if self.multiline == Some(Multiline::Prose) {
                    let step = if key == "down" {
                        LineMove::Down
                    } else {
                        LineMove::Up
                    };
                    self.line_target(step, window)
                } else {
                    multiline::vertical_index(&self.value, self.caret(), key == "down")
                };
                self.move_caret(target, mods.shift, window);
                cx.notify();
                cx.stop_propagation();
            }
            "backspace" => {
                if !self.read_only {
                    if self.selection.is_empty() {
                        let prev = self.prev_char_boundary(self.selection.start);
                        if prev < self.selection.start {
                            self.selection = prev..self.selection.start;
                            self.replace_text_in_range(None, "", window, cx);
                        }
                    } else {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                    cx.stop_propagation();
                }
            }
            "delete" if !self.read_only => {
                if self.selection.is_empty() {
                    let next = self.next_char_boundary(self.selection.end);
                    if next > self.selection.end {
                        self.selection = self.selection.end..next;
                        self.replace_text_in_range(None, "", window, cx);
                    }
                } else {
                    self.replace_text_in_range(None, "", window, cx);
                }
                cx.stop_propagation();
            }
            // Printable characters, dead keys, AltGr, and IME commits flow
            // exclusively through `EntityInputHandler::replace_text_in_range`.
            _ => {}
        }
    }

    fn index_for_mouse(&self, point: Point<Pixels>) -> usize {
        if self.multiline.is_some() {
            return self
                .code_layout
                .borrow()
                .as_ref()
                .filter(|layout| layout.text.as_ref() == self.value)
                .map_or_else(|| self.value.len(), |layout| layout.index_for_point(point));
        }
        let layout_ref = self.last_layout.borrow();
        let Some(layout) = layout_ref.as_ref() else {
            return self.value.len();
        };
        if layout.text.as_ref() != self.value {
            return self.value.len();
        }
        let rel_x =
            ((point.x - layout.bounds.origin.x) / layout.scale + layout.scroll_x).max(px(0.0));
        let mut idx = layout
            .shaped
            .closest_index_for_x(rel_x)
            .min(self.value.len());
        while idx > 0 && !self.value.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        cx.stop_propagation();

        if event.click_count >= 3 {
            self.dragging = false;
            self.select_all(Some(window), cx);
            return;
        }
        if event.click_count == 2 {
            let idx = self.index_for_mouse(event.position);
            self.selection = self.word_range_at(idx);
            self.selection_reversed = false;
            self.dragging = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        let idx = self.index_for_mouse(event.position);
        self.dragging = true;
        self.move_caret(idx, event.modifiers.shift, window);
        cx.notify();
    }

    fn handle_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        cx.stop_propagation();
        let idx = self.index_for_mouse(event.position);
        let hit_error = self
            .spell_errors
            .iter()
            .find(|err| err.range.start <= idx && idx <= err.range.end)
            .cloned();

        // Keep existing selection if right-clicking inside it; otherwise move caret.
        if self.selection.is_empty() || idx < self.selection.start || idx > self.selection.end {
            self.move_caret(idx, false, window);
            cx.notify();
        }

        self.open_context_menu(event.position, hit_error, window, cx);
    }

    /// Opens the edit flyout while preserving the current caret and selection.
    pub fn show_edit_menu_at(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_context_menu(position, None, window, cx);
    }

    fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        hit_error: Option<SpellError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu_serial = self.context_menu_serial.wrapping_add(1);
        let has_selection = !self.selection.is_empty();
        let has_text = !self.value.is_empty();
        let has_clipboard = clipboard::has_text(cx);
        let editable = !self.read_only;
        let can_undo = editable && !self.undo_stack.is_empty();
        let can_redo = editable && !self.redo_stack.is_empty();
        let standard = [
            (editable && has_selection).then_some(TextInputContextItem::Cut { enabled: true }),
            has_selection.then_some(TextInputContextItem::Copy { enabled: true }),
            (editable && has_clipboard).then_some(TextInputContextItem::Paste { enabled: true }),
            can_undo.then_some(TextInputContextItem::Undo),
            can_redo.then_some(TextInputContextItem::Redo),
            has_text.then_some(TextInputContextItem::SelectAll { enabled: true }),
        ];
        let build_standard = move |mut items: Vec<TextInputContextItem>| {
            if !items.is_empty() && standard.iter().any(Option::is_some) {
                items.push(TextInputContextItem::Separator);
            }
            items.extend(standard.into_iter().flatten());
            TextInputContextMenu { position, items }
        };

        let Some(error) = hit_error.filter(|_| editable) else {
            let menu = build_standard(Vec::new());
            self.fire_context_menu(menu, window, cx);
            return;
        };

        let word = self.value.get(error.range.clone()).unwrap_or("").to_owned();
        if word.is_empty() {
            let menu = build_standard(Vec::new());
            self.fire_context_menu(menu, window, cx);
            return;
        }

        // Fetch OS spelling suggestions off the UI thread (`TextBoxBase.cpp:5531-5647`),
        // then emit the complete WinUI-ordered context menu on the UI thread.
        let serial = self.context_menu_serial;
        let selection = self.selection.clone();
        let checker = spell_checker(cx);
        let bg = cx.background_executor().clone();
        let weak = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let suggestions = if error.kind == SpellErrorKind::Misspelling
                && let Some(checker) = checker
            {
                let word_for_bg = word.clone();
                bg.spawn(
                    async move { checker.suggestions(&word_for_bg, SPELL_SUGGESTION_MAX_COUNT) },
                )
                .await
            } else if let Some(rep) = error.replacement.clone() {
                vec![rep]
            } else {
                Vec::new()
            };

            drop(cx.update(|window, cx| {
                drop(weak.update(cx, |this, cx| {
                    if this.context_menu_serial != serial
                        || this.selection != selection
                        || !this.focus_handle.is_focused(window)
                        || this.value.get(error.range.clone()) != Some(word.as_str())
                    {
                        return;
                    }
                    let mut items = Vec::new();
                    for suggestion in suggestions {
                        items.push(TextInputContextItem::ReplaceSpelling {
                            range: error.range.clone(),
                            replacement: suggestion,
                        });
                    }
                    if !items.is_empty() {
                        items.push(TextInputContextItem::Separator);
                    }
                    let word_shared = SharedString::from(word);
                    match error.kind {
                        SpellErrorKind::Misspelling | SpellErrorKind::Replace => {
                            items.push(TextInputContextItem::AddToDictionary {
                                word: word_shared.clone(),
                            });
                            items.push(TextInputContextItem::IgnoreWord { word: word_shared });
                        }
                        SpellErrorKind::RepeatedWord => {
                            items.push(TextInputContextItem::DeleteRepeated {
                                range: error.range.clone(),
                            });
                            items.push(TextInputContextItem::IgnoreWord { word: word_shared });
                        }
                    }
                    let menu = build_standard(items);
                    this.fire_context_menu(menu, window, cx);
                }));
            }));
        })
        .detach();
    }

    fn fire_context_menu(
        &mut self,
        menu: TextInputContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(callback) = self.on_context_menu.take() {
            callback(menu, window, cx);
            if self.on_context_menu.is_none() {
                self.on_context_menu = Some(callback);
            }
        } else {
            let input = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                crate::text_menu::open(input, menu, window, cx);
            });
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging {
            return;
        }
        if !event.dragging() {
            self.dragging = false;
            cx.notify();
            return;
        }
        let idx = self.index_for_mouse(event.position);
        self.move_caret(idx, true, window);
        cx.notify();
    }

    fn handle_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        adjusted_range.replace(self.range_to_utf16(&range));
        self.value.get(range).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.last_edit_kind = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.value.encode_utf16().count())
    }

    fn text_input_editable_range(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        Some(0..self.value.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.take().is_some() {
            self.schedule_spell_check(cx);
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let sanitized = if self.multiline.is_some() {
            new_text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            sanitize_single_line(new_text)
        };
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selection.clone());
        let start = range.start.min(self.value.len());
        let end = range.end.min(self.value.len());

        // Typing over a completion goes on with the text before it.
        let is_single_insert = (start == end || self.completion_start() == Some(start))
            && sanitized.chars().count() == 1
            && !sanitized.starts_with(' ');
        self.push_undo(if is_single_insert {
            EditKind::InsertChar
        } else {
            EditKind::Other
        });

        self.value.replace_range(start..end, &sanitized);
        let caret = start + sanitized.len();
        self.selection = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;

        self.schedule_spell_check(cx);
        self.fire_on_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let sanitized = if self.multiline.is_some() {
            new_text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            sanitize_single_line(new_text)
        };
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selection.clone());
        let start = range.start.min(self.value.len());
        let end = range.end.min(self.value.len());

        if self.marked_range.is_none() {
            self.push_undo(EditKind::Other);
        }

        self.value.replace_range(start..end, &sanitized);
        if sanitized.is_empty() {
            self.marked_range = None;
        } else {
            self.marked_range = Some(start..start + sanitized.len());
        }

        let insert_start_u16 = self.offset_to_utf16(start);
        let inserted_u16_len = sanitized.encode_utf16().count();
        self.selection = new_selected_range_utf16.map_or_else(
            || start + sanitized.len()..start + sanitized.len(),
            |sel| {
                let s = insert_start_u16 + sel.start.min(inserted_u16_len);
                let e = insert_start_u16 + sel.end.min(inserted_u16_len);
                self.range_from_utf16(&(s..e))
            },
        );
        self.selection_reversed = false;

        self.fire_on_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if self.multiline.is_some() {
            let code = self.code_layout.borrow();
            let layout = code
                .as_ref()
                .filter(|layout| layout.text.as_ref() == self.value)?;
            return layout.range_bounds(range).reduce(|a, b| a.union(&b));
        }
        let layout_ref = self.last_layout.borrow();
        let layout = layout_ref.as_ref()?;
        if layout.text.as_ref() != self.value {
            return None;
        }
        let x0 = (layout.shaped.x_for_index(range.start) - layout.scroll_x) * layout.scale;
        let x1 = (layout.shaped.x_for_index(range.end) - layout.scroll_x) * layout.scale;
        Some(Bounds::from_corners(
            point(layout.bounds.left() + x0, layout.bounds.top()),
            point(layout.bounds.left() + x1, layout.bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        if self.multiline.is_some() {
            let code = self.code_layout.borrow();
            return code
                .as_ref()
                .filter(|layout| layout.text.as_ref() == self.value)
                .map_or_else(Vec::new, |layout| {
                    layout
                        .range_bounds(self.range_from_utf16(&range_utf16))
                        .collect()
                });
        }
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.multiline.is_some() {
            let code = self.code_layout.borrow();
            let layout = code
                .as_ref()
                .filter(|layout| layout.text.as_ref() == self.value)?;
            layout.bounds.localize(&pt)?;
            return Some(self.offset_to_utf16(layout.index_for_point(pt)));
        }
        let layout_ref = self.last_layout.borrow();
        let layout = layout_ref.as_ref()?;
        if layout.text.as_ref() != self.value {
            return None;
        }
        let local = layout.bounds.localize(&pt)?;
        let utf8 = layout
            .shaped
            .closest_index_for_x((local.x / layout.scale + layout.scroll_x).max(px(0.0)))
            .min(self.value.len());
        Some(self.offset_to_utf16(utf8))
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        !self.read_only
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        let (input_action, input_purpose) = match self.policy.scope {
            TextInputScope::Default => (TextInputAction::Unspecified, TextInputPurpose::Text),
            TextInputScope::Number => (TextInputAction::Unspecified, TextInputPurpose::Number),
            TextInputScope::Url => (TextInputAction::Go, TextInputPurpose::Url),
            TextInputScope::Search => (TextInputAction::Search, TextInputPurpose::Search),
        };
        TextInputConfiguration {
            autocorrect: self.policy.spell_check && self.policy.scope == TextInputScope::Default,
            suggestions: self.policy.text_prediction,
            input_action,
            input_purpose,
            ..TextInputConfiguration::default()
        }
    }
}

/// Custom GPUI [`Element`] that registers [`ElementInputHandler`], paints
/// selection/IME-underline/spell-check squiggles/caret, and publishes AccessKit
/// value and placeholder metadata.
struct TextInputElement {
    input: Entity<TextInput>,
    id: ElementId,
    label: SharedString,
    placeholder: SharedString,
    value: SharedString,
    read_only: bool,
    font: Font,
    font_size: Pixels,
    ink: Rgba,
    placeholder_color: Rgba,
    selection_bg: Rgba,
    squiggle_color: Rgba,
    caret: AnyElement,
}

struct TextInputPrepaint {
    shaped: ShapedLine,
    scroll_x: Pixels,
    is_empty: bool,
    selection: Range<usize>,
    caret: usize,
    focused: bool,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = TextInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::TextInput)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_label(self.label.as_ref());
        node.set_value(self.value.as_ref());
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.as_ref());
        }
        if self.read_only {
            node.set_read_only();
        }
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        style.min_size.height = (self.font_size * 1.25).ceil().into();
        let caret = self.caret.request_layout(window, cx);
        (window.request_layout(style, [caret], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let is_empty = input.value.is_empty();
        let display_text = if is_empty {
            input.placeholder.clone()
        } else {
            SharedString::from(input.value.clone())
        };
        let text_color = if is_empty {
            self.placeholder_color
        } else {
            self.ink
        };
        let runs = build_text_runs(
            display_text.len(),
            &self.font,
            text_color,
            if is_empty {
                None
            } else {
                input.marked_range.as_ref()
            },
            if is_empty || input.marked_range.is_some() {
                &[]
            } else {
                &input.spell_errors
            },
            self.squiggle_color,
        );
        let shaped = window
            .text_system()
            .shape_line(display_text, self.font_size, &runs, None);

        let focused = input.focus_handle.is_focused(window);
        let caret = input.caret();
        let caret_x = if is_empty {
            px(0.0)
        } else {
            shaped.x_for_index(caret)
        };
        let mut scroll_x = *input.scroll_x.borrow();
        let visible_w = (bounds.size.width - px(2.0)).max(px(0.0));
        if shaped.width <= visible_w {
            scroll_x = px(0.0);
        } else {
            if caret_x - scroll_x > visible_w {
                scroll_x = caret_x - visible_w;
            } else if caret_x < scroll_x {
                scroll_x = caret_x;
            }
            let max_scroll = (shaped.width - visible_w).max(px(0.0));
            scroll_x = scroll_x.clamp(px(0.0), max_scroll);
        }
        *input.scroll_x.borrow_mut() = scroll_x;
        let selection = input.selection.clone();
        self.caret.prepaint(window, cx);

        TextInputPrepaint {
            shaped,
            scroll_x,
            is_empty,
            selection,
            caret,
            focused,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, last_layout, caret_link) = {
            let input = self.input.read(cx);
            (
                input.focus_handle.clone(),
                Rc::clone(&input.last_layout),
                input.caret_link.clone(),
            )
        };

        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let line_height = self.font_size * 1.25;
        let text_top = bounds.origin.y + ((bounds.size.height - line_height) * 0.5).max(px(0.0));
        let origin = point(bounds.origin.x - prepaint.scroll_x, text_top);

        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if !prepaint.is_empty && !prepaint.selection.is_empty() {
                let x0 = prepaint.shaped.x_for_index(prepaint.selection.start) - prepaint.scroll_x;
                let x1 = prepaint.shaped.x_for_index(prepaint.selection.end) - prepaint.scroll_x;
                let sel_bounds = Bounds::new(
                    point(bounds.origin.x + x0, text_top),
                    size((x1 - x0).max(px(0.0)), line_height),
                );
                window.paint_quad(fill(sel_bounds, self.selection_bg));
            }

            drop(
                prepaint
                    .shaped
                    .paint(origin, line_height, TextAlign::Left, None, window, cx),
            );
        });

        let shows_caret = prepaint.focused && prepaint.selection.is_empty();
        caret_link.set(shows_caret.then(|| {
            let (caret_x, length) = if prepaint.is_empty {
                (px(0.0), 0)
            } else {
                (
                    prepaint.shaped.x_for_index(prepaint.caret) - prepaint.scroll_x,
                    prepaint.shaped.text.len(),
                )
            };
            Stop {
                text: (prepaint.caret, length),
                bounds: Bounds::new(
                    point(caret_x, text_top - bounds.origin.y),
                    size(px(1.5), line_height),
                ),
                ink: self.ink,
            }
        }));
        self.caret.paint(window, cx);

        // Cache shaped geometry for hit-testing and TSF `bounds_for_range`
        // (local RefCell only; no `cx.notify()` and no global writes).
        if prepaint.is_empty {
            *last_layout.borrow_mut() = None;
        } else {
            let hit_bounds = window.visual_bounds(bounds);
            let scale = if bounds.size.height > px(0.0) {
                f32::from(hit_bounds.size.height) / f32::from(bounds.size.height)
            } else {
                1.0
            };
            *last_layout.borrow_mut() = Some(CachedInputLayout {
                text: prepaint.shaped.text.clone(),
                bounds: hit_bounds,
                scale,
                scroll_x: prepaint.scroll_x,
                shaped: prepaint.shaped.clone(),
            });
        }
    }
}

/// Splits the line into `TextRun`s applying solid underline to IME marked text
/// and wavy red underline to Windows spell-check error spans.
fn build_text_runs(
    total_len: usize,
    font: &Font,
    color: Rgba,
    marked: Option<&Range<usize>>,
    spell_errors: &[SpellError],
    squiggle_color: Rgba,
) -> Vec<TextRun> {
    if total_len == 0 {
        return Vec::new();
    }
    let base_run = |len: usize, underline: Option<UnderlineStyle>| TextRun {
        len,
        font: font.clone(),
        color: color.into(),
        background_color: None,
        underline,
        strikethrough: None,
    };

    if let Some(marked) = marked {
        let start = marked.start.min(total_len);
        let end = marked.end.min(total_len);
        let mut runs = Vec::with_capacity(3);
        if start > 0 {
            runs.push(base_run(start, None));
        }
        if end > start {
            runs.push(base_run(
                end - start,
                Some(UnderlineStyle {
                    color: Some(color.into()),
                    thickness: px(1.0),
                    wavy: false,
                }),
            ));
        }
        if end < total_len {
            runs.push(base_run(total_len - end, None));
        }
        return runs;
    }

    if spell_errors.is_empty() {
        return vec![base_run(total_len, None)];
    }

    let mut runs = Vec::with_capacity(spell_errors.len() * 2 + 1);
    let mut cursor = 0_usize;
    for err in spell_errors {
        let start = err.range.start.clamp(cursor, total_len);
        let end = err.range.end.clamp(start, total_len);
        if start > cursor {
            runs.push(base_run(start - cursor, None));
        }
        if end > start {
            runs.push(base_run(
                end - start,
                Some(UnderlineStyle {
                    color: Some(squiggle_color.into()),
                    thickness: px(1.0),
                    wavy: true,
                }),
            ));
        }
        cursor = end;
    }
    if cursor < total_len {
        runs.push(base_run(total_len - cursor, None));
    }
    runs
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let window_id = window.window_handle().window_id();
        if self
            .activation_subscription
            .as_ref()
            .is_none_or(|(id, _)| *id != window_id)
        {
            let sub = cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() && this.dragging {
                    this.dragging = false;
                    cx.notify();
                }
            });
            self.activation_subscription = Some((window_id, sub));
        }
        self.settle_native_text(window, cx);
        let theme = cx.theme();
        let (ink, placeholder_color, font_size, font_weight, pad_inline, pad_block) = match self
            .variant
        {
            TextInputVariant::Bare => (
                self.ink_override.unwrap_or(theme.chrome_ink.text),
                self.placeholder_override.unwrap_or(theme.chrome_ink.muted),
                theme.scale_font(theme.typography.size),
                FontWeight::NORMAL,
                px(0.0),
                px(0.0),
            ),
            TextInputVariant::InlineRename => (
                self.ink_override.unwrap_or(theme.chrome_ink.text),
                self.placeholder_override.unwrap_or(theme.chrome_ink.muted),
                theme.scale_font(theme.typography.size),
                FontWeight::MEDIUM,
                crate::tokens::chrome::TAB_RENAME.inline_padding,
                crate::tokens::chrome::TAB_RENAME.inline_padding,
            ),
            TextInputVariant::Search { attached } | TextInputVariant::CommandBar { attached } => {
                let row_supplies_padding =
                    matches!(self.variant, TextInputVariant::CommandBar { .. });
                // Exact metrics from `search_input_style.cpp:39-53`.
                let pad_x = if row_supplies_padding {
                    px(0.0)
                } else if attached {
                    theme.spacing.field_padding
                } else {
                    OVERLAY.input_padding
                };
                let pad_y = if attached || row_supplies_padding {
                    px(0.0)
                } else {
                    OVERLAY.input_padding
                };
                (
                    self.ink_override.unwrap_or(theme.search.input),
                    self.placeholder_override
                        .unwrap_or(theme.search.description),
                    search_font_size(theme, attached),
                    FontWeight::MEDIUM,
                    pad_x,
                    pad_y,
                )
            }
        };

        let selection_bg = theme.text_selection();
        let squiggle_color = if theme.system.high_contrast {
            ink
        } else {
            SPELL_SQUIGGLE_COLOR
        };
        let font = Font {
            family: theme.typography.family.clone(),
            weight: font_weight,
            ..Font::default()
        };

        let inner = TextInputElement {
            input: cx.entity(),
            id: (self.id.clone(), "text-field").into(),
            label: self
                .label_provider
                .map_or_else(|| self.label.clone(), |label| label()),
            placeholder: self.placeholder.clone(),
            value: SharedString::from(self.value.clone()),
            read_only: self.read_only,
            font,
            font_size,
            ink,
            placeholder_color,
            selection_bg,
            squiggle_color,
            caret: self.caret_view.clone().into_any_element(),
        };

        let inner = match self.multiline {
            Some(Multiline::Code { .. }) => multiline::CodeInputElement(inner).into_any_element(),
            Some(Multiline::Prose) => prose::ProseInputElement(inner).into_any_element(),
            None => inner.into_any_element(),
        };
        let code_height = match self.multiline {
            Some(Multiline::Code { height }) => Some(height),
            Some(Multiline::Prose) | None => None,
        };

        let drag_capture = self.dragging.then(|| {
            let weak = cx.entity().downgrade();
            let move_weak = weak.clone();
            let up_weak = weak;
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let move_weak = move_weak;
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture {
                            drop(move_weak.update(cx, |this, cx| {
                                this.handle_mouse_move(event, window, cx);
                            }));
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            drop(up_weak.update(cx, |this, cx| {
                                this.handle_mouse_up(event, window, cx);
                            }));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });

        let min_h = (font_size * 1.25).ceil() + pad_block * 2.0;

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .w_full()
            .h_full()
            .min_h(min_h)
            .when_some(code_height, Styled::h)
            .when(self.multiline.is_some(), |input| {
                input.on_scroll(cx.listener(Self::scroll_code))
            })
            .flex()
            .items_center()
            .px(pad_inline)
            .py(pad_block)
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(Self::handle_right_mouse_down),
            )
            .children(drag_capture)
            .child(inner)
    }
}

/// The text size of a search field, in a toolbar or on its own.
#[must_use]
pub fn search_font_size(theme: &Theme, attached: bool) -> Pixels {
    let scale = if attached {
        1.0
    } else {
        // The other looks have one size for every field.
        theme.pick(|_| 1.0, OVERLAY.input_font_scale)
    };
    theme.scale_font(theme.typography.size * scale)
}

/// The font of a search field.
#[must_use]
pub fn search_font(theme: &Theme) -> Font {
    Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::MEDIUM,
        ..Font::default()
    }
}

fn sanitize_single_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

//! The chat beside a page and in a new tab: where its parts are in the window,
//! and what the user does in them.

use std::rc::Rc;

use gpui::{App, Context, Entity, prelude::*};
use kr_core::{
    core::{geometry::Rect, ids::AgentRecordId},
    layout::chat_panel::{ChatParts, ChatPlace, chat_edge, split_chat},
    metrics::chat_panel::FOOTER_HEIGHT,
    model::{
        address::AddressSelection,
        agent::{AgentCommand, AgentOption, ChatRow},
        agent_programs::{ProgramAccess, ProgramAction},
        agent_requests::AgentDecision,
        window::WindowFlag,
    },
    presentation::model_picker::PickerScope,
    state::store::{Changes, Dirty},
};
use kr_ui::Appearance;

use super::{ShellSession, has_any_dirty};
use crate::{
    ChatPart, ChromeSurface, DirtySignal, TextInputSurface,
    assistant::{ChatLook, ChatPlacement},
    chrome::{backdrop::rgba_to_core_color, gradient_renderer::GradientSurface},
};

/// The surface with the chat's field.
const FIELD: TextInputSurface = TextInputSurface::Chrome(ChromeSurface::Chat(ChatPart::Bottom));

pub(super) struct SessionChat {
    signal: Entity<DirtySignal>,
    /// The chat has a plain background, so this one stays empty.
    pub(super) backdrop: Entity<GradientSurface>,
    place: ChatPlace,
    /// The width that the layout used last.
    width: Option<f32>,
    edge: Rect,
    /// What the part under the answers needs.
    footer: f32,
    parts: ChatParts,
    /// What the browser knows.
    placed: ChatPlacement,
    /// Rises when something else takes the keyboard from the field.
    left: u32,
    /// What the button in the address field shows.
    toggle: Option<bool>,
}

impl SessionChat {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            signal: cx.new(|_| DirtySignal),
            backdrop: cx.new(|_| GradientSurface::new()),
            place: ChatPlace::Hidden,
            width: None,
            edge: Rect::default(),
            footer: FOOTER_HEIGHT,
            parts: ChatParts::default(),
            placed: ChatPlacement::default(),
            left: 0,
            toggle: None,
        }
    }
}

impl ShellSession {
    /// Changes that reach the chat's parts.
    #[must_use]
    pub fn chat_signal(&self) -> Entity<DirtySignal> {
        self.chat.signal.clone()
    }

    /// One of the interface's two parts of the chat, in window client DIPs.
    /// Empty while the window shows no chat.
    #[must_use]
    pub const fn chat_region(&self, part: ChatPart) -> Rect {
        match part {
            ChatPart::Top => self.chat.parts.top,
            ChatPart::Bottom => self.chat.parts.bottom,
            ChatPart::Edge => self.chat.edge,
        }
    }

    /// Where the browser shows the answers. Empty while there are none.
    #[must_use]
    pub const fn chat_transcript(&self) -> Rect {
        self.chat.parts.transcript
    }

    /// Whether the user types in the chat's field.
    #[must_use]
    pub fn chat_typing(&self) -> bool {
        self.active_text_input == Some(FIELD)
    }

    pub(crate) const fn chat_left(&self) -> u32 {
        self.chat.left
    }

    /// Whether the window has to make room for the chat, or can take it back.
    pub(super) fn chat_moved(&mut self) -> bool {
        let place = self.store.chat_place();
        let width = self.store.chat_panel().width();
        let moved = std::mem::replace(&mut self.chat.place, place) != place;
        let resized = std::mem::replace(&mut self.chat.width, width) != width;
        moved || (resized && place == ChatPlace::Docked)
    }

    /// Gives the chat beside the page another width, or its own one again.
    /// The browser remembers it once the user is `done`.
    pub(crate) fn resize_chat(&mut self, width: Option<f32>, done: bool, cx: &mut Context<Self>) {
        let changes = self.store.resize_chat(width);
        self.apply_changes(changes, cx);
        if done {
            let width = self.store.chat_panel().whole_width();
            self.assistant_command(AgentCommand::SetChatWidth(width), cx);
        }
    }

    /// Divides the chat's room again, and tells the browser its part.
    pub(super) fn place_chat(&mut self, cx: &mut Context<Self>) {
        let layout = self.layout;
        let region = if self.chat.place == ChatPlace::Hidden {
            Rect::default()
        } else if layout.chat_page {
            layout.card
        } else {
            layout.chat_panel
        };
        let answers = self.store.agent().options.has(AgentOption::Transcript);
        let parts = split_chat(region, self.chat.footer, answers);
        let edge = chat_edge(&layout);
        let edge_moved = std::mem::replace(&mut self.chat.edge, edge) != edge;
        if std::mem::replace(&mut self.chat.parts, parts) != parts || edge_moved {
            self.chat.signal.update(cx, |_, cx| cx.notify());
            self.cover_moved(cx);
            if parts.bottom.is_empty() {
                self.leave_chat_text(cx);
            }
            cx.notify();
        }
        let placed = if region.is_empty() {
            ChatPlacement::default()
        } else {
            ChatPlacement {
                chat: region,
                transcript: parts.transcript,
                radius: layout.card_radius,
                full_page: self.chat.place == ChatPlace::Page,
                look: self.chat_look(cx),
            }
        };
        if std::mem::replace(&mut self.chat.placed, placed) != placed {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.place_chat(placed, cx));
        }
    }

    fn chat_look(&self, cx: &App) -> ChatLook {
        let theme = self.resolved_theme(cx);
        ChatLook {
            dark: matches!(theme.appearance, Appearance::Dark),
            background: rgba_to_core_color(theme.palette.page_background),
            border: rgba_to_core_color(theme.search.border),
            text: rgba_to_core_color(theme.search.input),
            accent: rgba_to_core_color(theme.accent),
            accent_text: rgba_to_core_color(theme.accent_ink()),
        }
    }

    pub(super) fn notify_chat(&mut self, changes: Changes, cx: &mut Context<Self>) {
        if has_any_dirty(
            changes,
            &[Dirty::Agent, Dirty::Theme, Dirty::Settings, Dirty::Window],
        ) {
            self.place_chat(cx);
            let toggle = self.chat_toggle();
            if std::mem::replace(&mut self.chat.toggle, toggle) != toggle {
                for signal in [&self.toolbar_signal, &self.sidebar_signal] {
                    signal.update(cx, |_, cx| cx.notify());
                }
            }
        }
        if self.chat.place != ChatPlace::Hidden
            && has_any_dirty(
                changes,
                &[
                    Dirty::Agent,
                    Dirty::ActiveTab,
                    Dirty::Tabs,
                    Dirty::Images,
                    Dirty::Theme,
                    Dirty::Text,
                    Dirty::Settings,
                ],
            )
        {
            self.chat.signal.update(cx, |_, cx| cx.notify());
        }
    }

    /// Makes the part under the answers `height` high, which its content needs.
    pub(crate) fn set_chat_footer(&mut self, height: f32, cx: &mut Context<Self>) {
        let height = height.ceil();
        if self.chat.footer.to_bits() != height.to_bits() {
            self.chat.footer = height;
            self.place_chat(cx);
        }
    }

    /// Opens or closes the chat beside the page. `focus` gives its field the
    /// keyboard.
    pub fn show_chat(&mut self, open: bool, focus: bool, cx: &mut Context<Self>) {
        let changes = if open && self.store.chat_place() == ChatPlace::Page {
            if focus {
                self.store.focus_chat()
            } else {
                Changes::EMPTY
            }
        } else {
            self.store.show_chat_panel(open, focus)
        };
        if open && !changes.is_empty() {
            self.assistant_command(AgentCommand::Prepare, cx);
        }
        self.apply_changes(changes, cx);
    }

    /// Whether the chat beside the page is open. `None` where a button for it
    /// has nothing to do: no chat in this window, or the chat is the page.
    #[must_use]
    pub(crate) fn chat_toggle(&self) -> Option<bool> {
        if !self.store.chat_available() {
            return None;
        }
        match self.store.chat_place() {
            ChatPlace::Page => None,
            ChatPlace::Docked => Some(true),
            ChatPlace::Hidden => Some(false),
        }
    }

    /// Opens the chat where the user is, or closes the one beside the page.
    pub(crate) fn toggle_chat(&mut self, cx: &mut Context<Self>) {
        if self.chat_toggle() == Some(true) {
            self.close_chat(cx);
        } else if self.store.on_start_page() {
            // A question asked there fills the tab.
            self.focus_address(true, cx);
            self.open_chat(cx);
        } else {
            self.show_chat(true, true, cx);
        }
    }

    /// Writes a question that the user can change before it's sent.
    pub fn suggest_question(&mut self, text: String, cx: &mut Context<Self>) {
        let changes = self.store.suggest_question(text);
        self.show_chat(true, false, cx);
        self.apply_changes(changes, cx);
    }

    /// Closes the chat beside the page, which goes on by itself.
    pub(crate) fn close_chat(&mut self, cx: &mut Context<Self>) {
        let typing = self.chat_typing();
        self.show_chat(false, false, cx);
        if typing {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.focus_page(cx));
        }
    }

    /// Goes on with a saved chat, where the chat is now or beside the page.
    pub(crate) fn open_saved_chat(&mut self, chat: AgentRecordId, cx: &mut Context<Self>) {
        self.show_chat(true, true, cx);
        self.assistant_command(AgentCommand::Open(chat), cx);
    }

    /// Ends the shown chat, and leaves an empty one in its place.
    pub(crate) fn start_new_chat(&mut self, cx: &mut Context<Self>) {
        self.assistant_command(AgentCommand::Close, cx);
        let changes = self.store.reset_chat_pages() | self.store.focus_chat();
        self.apply_changes(changes, cx);
    }

    /// Gives the chat a tab of its own, or puts it beside a page.
    pub(crate) fn move_chat(&mut self, to_tab: bool, cx: &mut Context<Self>) {
        let changes = self.store.show_chat_panel(!to_tab, true);
        self.assistant_command(AgentCommand::FillTab(to_tab), cx);
        self.apply_changes(changes, cx);
    }

    /// Records typing in the chat's field.
    pub(crate) fn edit_question(
        &mut self,
        text: String,
        selection: AddressSelection,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.edit_question(text, selection);
        if !changes.is_empty() {
            // Later questions go on with what was said, which the search engine
            // knows nothing about.
            let text = if self.store.agent().chat.is_none() {
                self.store.chat_panel().question().text.trim().to_owned()
            } else {
                String::new()
            };
            self.suggest_searches(text, cx);
        }
        self.apply_changes(changes, cx);
    }

    /// Asks the browser for `command`, if there is one, after it changed what
    /// the chat shows.
    fn follow_question(&mut self, command: Option<AgentCommand>, cx: &mut Context<Self>) {
        let Some(command) = command else {
            return;
        };
        self.assistant_command(command, cx);
        self.apply_changes(Dirty::Agent.into(), cx);
    }

    pub(crate) fn send_message(&mut self, cx: &mut Context<Self>) {
        let command = self.store.take_question();
        self.follow_question(command, cx);
    }

    pub(crate) fn send_suggestion(&mut self, index: usize, cx: &mut Context<Self>) {
        let command = self.store.take_suggestion(index);
        self.follow_question(command, cx);
    }

    /// Does what a row of an empty chat offers.
    pub(crate) fn take_chat_row(&mut self, row: ChatRow, text: &str, cx: &mut Context<Self>) {
        let command = self.store.take_chat_row(row, text);
        self.follow_question(command, cx);
    }

    /// Asks what the search engine suggested, in place of what was typed.
    pub(crate) fn ask_suggested(&mut self, question: &str, cx: &mut Context<Self>) {
        let changes = self.store.clear_question();
        self.suggest_searches(String::new(), cx);
        self.apply_changes(changes, cx);
        self.take_chat_row(ChatRow::Suggested, question, cx);
    }

    pub(crate) fn turn_suggestions(&mut self, on: bool, cx: &mut Context<Self>) {
        let command = self.store.turn_suggestions(on);
        self.follow_question(Some(command), cx);
    }

    pub(crate) fn stop_answer(&self, cx: &mut Context<Self>) {
        self.assistant_command(AgentCommand::Stop, cx);
    }

    /// Answers a request, whose card goes at once.
    pub(crate) fn answer_request(
        &mut self,
        request: AgentRecordId,
        decision: AgentDecision,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.remove_agent_request(request);
        if changes.is_empty() {
            return;
        }
        self.assistant_command(AgentCommand::Answer(request, decision), cx);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn choose_program(&mut self, program: AgentRecordId, cx: &mut Context<Self>) {
        let changes = self.store.choose_program(program);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn choose_program_access(&mut self, access: ProgramAccess, cx: &mut Context<Self>) {
        let changes = self.store.choose_program_access(access);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn edit_program_task(
        &mut self,
        text: String,
        selection: AddressSelection,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.edit_program_task(text, selection);
        self.apply_changes(changes, cx);
    }

    /// Asks for the card that hands what the user typed to a program. It comes
    /// up in the chat beside the page.
    pub(crate) fn offer_hand_over(&mut self, scope: PickerScope, cx: &mut Context<Self>) {
        let action = self.store.hand_over_offer(scope);
        self.program_action(action, cx);
        if scope == PickerScope::Question {
            self.dismiss_address(cx);
        }
    }

    /// Starts the program on the hand-over card with the chat's task.
    pub(crate) fn hand_over_chat(&self, cx: &mut Context<Self>) {
        if let Some(action) = self.store.hand_over_action() {
            self.program_action(action, cx);
        }
    }

    pub(crate) fn program_action(&self, action: ProgramAction, cx: &mut Context<Self>) {
        self.assistant_command(AgentCommand::Program(action), cx);
    }

    /// Gives the keyboard to one of the chat's fields.
    pub(crate) fn claim_chat_text(&mut self, cx: &mut Context<Self>) {
        if self.chat.parts.bottom.is_empty() {
            return;
        }
        if self.store.window().window.flags.has(WindowFlag::Active) {
            self.claim_text_input(FIELD, cx);
        } else {
            // The press that brings the window to the front can come first.
            // `resume_chat_text` goes on from here.
            self.active_text_input = Some(FIELD);
        }
    }

    /// A press elsewhere takes the keyboard from the chat's fields. What was
    /// typed stays.
    pub fn leave_chat_text(&mut self, cx: &mut Context<Self>) {
        self.release_text_input(FIELD, cx);
    }

    /// Gives the chat's field the keyboard back when the window is active again.
    pub(super) fn resume_chat_text(&mut self, cx: &mut Context<Self>) {
        if self.window_active && self.chat_typing() {
            self.claim_chat_text(cx);
        }
    }

    pub(super) fn chat_text_left(&mut self, cx: &mut Context<Self>) {
        self.chat.left = self.chat.left.wrapping_add(1);
        self.chat.signal.update(cx, |_, cx| cx.notify());
    }
}

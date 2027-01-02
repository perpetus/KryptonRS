//! The chat beside a page and the one that fills a new tab: where it is, and
//! what the user sends from there.

use crate::{
    core::ids::AgentRecordId,
    layout::chat_panel::ChatPlace,
    model::{
        address::{AddressSelection, address_text_length},
        agent::{AgentCommand, AgentOption, ChatMessage, ChatRequest, ChatRow, ReadyQuestion},
        agent_programs::{HandOver, HandOverFlag, ProgramAccess, ProgramAction},
    },
    presentation::model_picker::PickerScope,
    state::{
        agent::ChatDraft,
        chat_pages::ChatField,
        chat_panel::{ChatPanel, HandOverForm},
        store::{Changes, Dirty, Store, change},
    },
};

/// Records typing in one of the chat's fields.
fn edit(draft: &mut ChatDraft, text: String, selection: AddressSelection) -> bool {
    let same = draft.text == text && draft.selection == selection;
    if same || address_text_length(text.as_bytes(), Some(selection)).is_none() {
        return false;
    }
    draft.edit(text, selection);
    true
}

impl Store {
    #[must_use]
    pub const fn chat_panel(&self) -> &ChatPanel {
        &self.chat_panel
    }

    /// Where the window shows its chat now.
    #[must_use]
    pub fn chat_place(&self) -> ChatPlace {
        if !self.chat_available() {
            ChatPlace::Hidden
        } else if self.on_chat_tab() {
            ChatPlace::Page
        } else if self.chat_panel.open {
            ChatPlace::Docked
        } else {
            ChatPlace::Hidden
        }
    }

    /// Opens or closes the chat beside the page. `focus` gives the keyboard to
    /// its field.
    #[must_use]
    pub fn show_chat_panel(&mut self, open: bool, focus: bool) -> Changes {
        let open = open && self.chat_available();
        let changed = std::mem::replace(&mut self.chat_panel.open, open) != open;
        let focus = if open && focus {
            self.focus_chat()
        } else {
            Changes::EMPTY
        };
        change(Dirty::Agent, changed) | focus
    }

    /// Gives the chat beside the page another width, or its own one again.
    #[must_use]
    pub fn resize_chat(&mut self, width: Option<f32>) -> Changes {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a width is a small positive number"
        )]
        let width = width.map(|width| width.max(1.0) as u32);
        let changed = std::mem::replace(&mut self.chat_panel.width, width) != width;
        change(Dirty::Agent, changed)
    }

    /// Follows the width that the browser remembers. A report that repeats the
    /// last one can be older than what the user just did.
    pub(super) fn restore_chat_width(&mut self, saved: Option<u32>) -> bool {
        let known = std::mem::replace(&mut self.chat_panel.saved_width, saved);
        known != saved && std::mem::replace(&mut self.chat_panel.width, saved) != saved
    }

    /// Asks for the keyboard in the chat's field.
    #[must_use]
    pub fn focus_chat(&mut self) -> Changes {
        self.chat_panel.focus = self.chat_panel.focus.wrapping_add(1);
        Dirty::Agent.into()
    }

    /// Opens the chat for a question from the search bar. On a new tab page
    /// the browser says when the chat fills it.
    pub(super) fn show_asked_chat(&mut self, new_tab: bool) -> Changes {
        if new_tab {
            Changes::EMPTY
        } else {
            self.show_chat_panel(true, true)
        }
    }

    #[must_use]
    pub fn edit_question(&mut self, text: String, selection: AddressSelection) -> Changes {
        let changed = edit(&mut self.chat_panel.question, text, selection);
        change(Dirty::Agent, changed)
    }

    /// Empties the chat's own field.
    #[must_use]
    pub fn clear_question(&mut self) -> Changes {
        self.chat_panel.question.clear();
        Dirty::Agent.into()
    }

    /// Writes a question that the user can change before sending it.
    #[must_use]
    pub fn suggest_question(&mut self, text: String) -> Changes {
        self.chat_panel.question.set(text);
        self.focus_chat()
    }

    /// Whether the chat's own question can be sent now.
    #[must_use]
    pub fn question_ready(&self) -> bool {
        !self.chat_panel.question.text.trim().is_empty()
            && !self.agent.status.live()
            && self.agent.chat_model().is_some()
    }

    /// Takes the question for the browser, if it can be sent.
    pub fn take_question(&mut self) -> Option<AgentCommand> {
        if !self.question_ready() {
            return None;
        }
        let text = self.chat_panel.question.text.trim().to_owned();
        let command = self.question_command(text, false)?;
        self.chat_panel.question.clear();
        self.chat_panel.pages.sent();
        self.chat_panel.suggestions_off = false;
        Some(command)
    }

    /// Sends one of the suggested questions word for word.
    pub fn take_suggestion(&mut self, index: usize) -> Option<AgentCommand> {
        if self.agent.status.live() {
            return None;
        }
        let text = self.agent.suggestions.get(index)?.text.clone();
        let command = self.question_command(text, true)?;
        self.agent.suggestions.clear();
        self.chat_panel.pages.sent();
        Some(command)
    }

    /// Does what a row of an empty chat offers.
    pub fn take_chat_row(&self, row: ChatRow, text: &str) -> Option<AgentCommand> {
        match row {
            ChatRow::Ask(ReadyQuestion::SummarizePage | ReadyQuestion::StudyCards) => {
                let mut command = self.question_command(text.to_owned(), false)?;
                if let AgentCommand::Ask(request) = &mut command
                    && let Some(page) = self.page_left_out(ChatField::Chat)
                {
                    // The question is about the page the user sees.
                    request.pages.insert(0, page);
                }
                Some(command)
            }
            ChatRow::Suggested => self.question_command(text.to_owned(), false),
            ChatRow::Open(chat) => Some(AgentCommand::Open(chat)),
            ChatRow::Connect(provider) => Some(AgentCommand::Connect(provider)),
            ChatRow::CancelConnect(provider) => Some(AgentCommand::CancelConnect(provider)),
            ChatRow::Search => None,
        }
    }

    /// Goes on with the shown chat, or starts one.
    fn question_command(&self, text: String, suggested: bool) -> Option<AgentCommand> {
        let agent = &self.agent;
        let pick = agent.chat_model()?.to_pick();
        let pages = self.chat_pages(ChatField::Chat);
        let Some(chat) = agent.chat else {
            return Some(AgentCommand::Ask(ChatRequest {
                text,
                pick,
                pages,
                new_tab: false,
            }));
        };
        let message = ChatMessage {
            text,
            suggested,
            pick,
            pages,
        };
        Some(if agent.options.has(AgentOption::SavedTranscript) {
            AgentCommand::Resume { chat, message }
        } else {
            AgentCommand::Send(message)
        })
    }

    /// Turns the suggestions off, or back on.
    pub fn turn_suggestions(&mut self, on: bool) -> AgentCommand {
        self.agent.suggestions.clear();
        self.chat_panel.suggestions_off = !on;
        AgentCommand::SetPromptSuggestions(on)
    }

    /// Follows the card that the browser published. What the user chose on it
    /// stays while it's the same card.
    pub(super) fn follow_hand_over(&mut self, card: Option<&HandOver>) {
        if card.is_none() {
            self.drop_handed_over();
        }
        let form = &mut self.chat_panel.hand_over;
        match card {
            Some(card) if form.as_ref().is_some_and(|form| form.card == card.id) => {}
            Some(card) => *form = Some(HandOverForm::of(card)),
            None => *form = None,
        }
    }

    /// A program that started has what the user typed, so the fields let go of
    /// it.
    fn drop_handed_over(&mut self) {
        let started = self.agent.hand_over().is_some_and(|card| {
            card.flags.has(HandOverFlag::Starting) && !card.flags.has(HandOverFlag::Failed)
        });
        let Some(form) = self.chat_panel.hand_over.as_ref().filter(|_| started) else {
            return;
        };
        for typed in [&mut self.chat_panel.question, &mut self.agent.draft] {
            let text = typed.text.trim();
            if !text.is_empty() && form.task.text.contains(text) {
                typed.clear();
            }
        }
    }

    #[must_use]
    pub fn choose_program(&mut self, program: AgentRecordId) -> Changes {
        let Some(form) = &mut self.chat_panel.hand_over else {
            return Changes::EMPTY;
        };
        let changed = form.program != Some(program);
        form.program = Some(program);
        change(Dirty::Agent, changed)
    }

    #[must_use]
    pub fn choose_program_access(&mut self, access: ProgramAccess) -> Changes {
        let Some(form) = &mut self.chat_panel.hand_over else {
            return Changes::EMPTY;
        };
        let changed = std::mem::replace(&mut form.access, access) != access;
        change(Dirty::Agent, changed)
    }

    #[must_use]
    pub fn edit_program_task(&mut self, text: String, selection: AddressSelection) -> Changes {
        let changed = match &mut self.chat_panel.hand_over {
            Some(form) => edit(&mut form.task, text, selection),
            None => false,
        };
        change(Dirty::Agent, changed)
    }

    /// Asks for the card, with the question that stands in the search bar or in
    /// the chat.
    #[must_use]
    pub fn hand_over_offer(&self, scope: PickerScope) -> ProgramAction {
        let typed = match scope {
            PickerScope::Question => &self.agent.draft,
            PickerScope::Chat => &self.chat_panel.question,
        };
        ProgramAction::Offer(typed.text.trim().to_owned())
    }

    /// What the card's main button does, once there is a program and a task.
    #[must_use]
    pub fn hand_over_action(&self) -> Option<ProgramAction> {
        let card = self.agent.hand_over()?;
        let form = self.chat_panel.hand_over()?;
        let task = form.task.text.trim();
        if task.is_empty() || card.flags.has(HandOverFlag::Starting) {
            return None;
        }
        Some(ProgramAction::Start {
            card: form.card,
            program: form.program?,
            access: form.access,
            task: task.to_owned(),
        })
    }
}

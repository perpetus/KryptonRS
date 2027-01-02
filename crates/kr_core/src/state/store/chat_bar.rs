//! Chat mode of the command bar. What is typed there stays in the interface
//! until the user sends it: the browser's address field counts as closed.

use crate::{
    model::{
        address::{AddressSelection, address_text_length},
        agent::{AgentOption, ChatRequest, ChatRow},
        navigation::Disposition,
        suggestions::Suggestion,
    },
    state::{
        chat_pages::ChatField,
        command_bar::BarMode,
        store::{
            Changes, Dirty, Store,
            command_bar::{AddressEffects, AddressQuery, AddressSubmitAction},
        },
    },
};

/// How far a chat row's arrow key goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatStep {
    Next,
    Previous,
}

impl Store {
    /// Whether this window's search bar has a chat at all.
    #[must_use]
    pub fn chat_available(&self) -> bool {
        self.agent.enabled() && !self.is_quick_address_only()
    }

    /// Whether the open search bar can turn into a chat.
    #[must_use]
    pub fn chat_offered(&self) -> bool {
        let bar = &self.command_bar;
        self.chat_available() && bar.open && bar.mode == BarMode::Address && bar.keyword.is_none()
    }

    /// Whether Tab opens the chat. A site shortcut on offer keeps the key, and
    /// so do commands.
    #[must_use]
    pub fn tab_opens_chat(&self) -> bool {
        let bar = &self.command_bar;
        let shortcut = bar.typed_text().starts_with(['>', '!'])
            || bar
                .selected()
                .and_then(|row| bar.suggestions().get(row))
                .is_some_and(|row| row.completes || row.tab_searches_site);
        self.chat_offered() && !shortcut
    }

    /// Turns the open search bar into a chat with what was typed. The search
    /// keeps its own text for the way back. The rows of the search stay until
    /// [`Self::set_chat_rows`] replaces them.
    #[must_use]
    pub fn open_chat(&mut self) -> AddressEffects {
        if !self.chat_offered() {
            return AddressEffects::default();
        }
        let cancel_suggestions = self.command_bar.browser_request_id();
        let bar = &mut self.command_bar;
        if bar.typed && !bar.nothing_typed() {
            self.agent.draft.bring(bar.typed_text());
        }
        bar.mode = BarMode::Chat;
        let pages = self.reset_chat_pages();
        AddressEffects {
            changes: pages | Dirty::CommandBar.into() | Dirty::Agent.into(),
            cancel_suggestions,
            notify_address_state: true,
            stop_dictation: true,
            ..AddressEffects::default()
        }
    }

    /// Turns the bar that just opened for a new tab into a chat, where the user
    /// chose that new tabs start with one.
    pub(super) fn start_with_chat(&mut self, opened: AddressEffects) -> AddressEffects {
        let new_tab = self.command_bar.launcher || self.on_start_page();
        if !new_tab || !self.agent.options.has(AgentOption::NewTabChat) {
            return opened;
        }
        let chat = self.open_chat();
        if chat.changes.is_empty() {
            return opened;
        }
        AddressEffects {
            changes: opened.changes | chat.changes,
            query_suggestions: None,
            notify_address_state: true,
            ..opened
        }
    }

    /// Goes back to the search with the text it had. The question stays a
    /// draft in the chat.
    #[must_use]
    pub fn leave_chat(&mut self, supports_snapshots: bool) -> AddressEffects {
        let bar = &mut self.command_bar;
        if !bar.open || bar.mode != BarMode::Chat {
            return AddressEffects::default();
        }
        bar.mode = BarMode::Address;
        bar.set_selection(None);
        let request = bar.begin_query();
        let text = bar.text.clone();
        let query_suggestions = if text.is_empty() && !supports_snapshots {
            let _accepted = bar.set_suggestions(request, Vec::new(), 0);
            None
        } else {
            Some(AddressQuery { request, text })
        };
        AddressEffects {
            changes: Changes::from(Dirty::CommandBar) | Dirty::Agent.into(),
            query_suggestions,
            notify_address_state: true,
            ..AddressEffects::default()
        }
    }

    /// Records typing in the chat.
    #[must_use]
    pub fn edit_chat(&mut self, text: String, selection: AddressSelection) -> Changes {
        let draft = &mut self.agent.draft;
        if !self.command_bar.chatting()
            || (draft.text == text && draft.selection == selection)
            || address_text_length(text.as_bytes(), Some(selection)).is_none()
        {
            return Changes::EMPTY;
        }
        draft.edit(text, selection);
        self.command_bar.set_selection(None);
        Dirty::CommandBar.into()
    }

    /// Lists what the chat offers for its text. No row starts out highlighted,
    /// so Enter sends the question.
    pub fn set_chat_rows(&mut self, rows: Vec<Suggestion>) {
        let bar = &mut self.command_bar;
        let listed = !bar.waiting_for_suggestions()
            && bar.display_suggestions() == rows
            && bar.suggestions().len() == rows.len();
        if bar.chatting() && !listed {
            bar.set_local_suggestions(rows, false);
            bar.set_selection(None);
        }
    }

    /// Moves between the text and the rows below it. The text comes before the
    /// first row, and the last row is the end.
    #[must_use]
    pub fn step_chat_row(&mut self, step: ChatStep) -> Changes {
        let bar = &mut self.command_bar;
        let count = bar.suggestions().len();
        if !bar.chatting() || count == 0 {
            return Changes::EMPTY;
        }
        let before = bar.selected();
        let next = match (before, step) {
            (None, ChatStep::Next) => Some(0),
            (Some(row), ChatStep::Next) => Some((row + 1).min(count - 1)),
            (None | Some(0), ChatStep::Previous) => None,
            (Some(row), ChatStep::Previous) => Some(row - 1),
        };
        bar.set_selection(next);
        super::change(Dirty::CommandBar, before != next)
    }

    /// Sends the question, or does what the chosen row offers. The bar stays
    /// open while there's nothing to send or nobody to answer.
    pub(super) fn submit_chat(
        &mut self,
        row: Option<usize>,
        disposition: Disposition,
    ) -> AddressEffects {
        let row = row
            .and_then(|index| self.command_bar.suggestions().get(index))
            .and_then(|row| Some((row.chat?, row.contents.clone())));
        let text = self.agent.draft.text.trim();
        let submit = match row {
            Some((ChatRow::Open(chat), _)) => AddressSubmitAction::OpenChat(chat),
            Some((ChatRow::Connect(provider), _)) => {
                return AddressEffects {
                    submit: AddressSubmitAction::Connect(provider),
                    ..AddressEffects::default()
                };
            }
            Some((ChatRow::CancelConnect(provider), _)) => {
                return AddressEffects {
                    submit: AddressSubmitAction::CancelConnect(provider),
                    ..AddressEffects::default()
                };
            }
            Some((ChatRow::Search, _)) if !text.is_empty() => AddressSubmitAction::Navigate {
                text: text.to_owned(),
                disposition: self.command_bar.disposition(disposition),
            },
            Some((ChatRow::Search, _)) => return AddressEffects::default(),
            asked => {
                let text = match asked {
                    Some((_, question)) => question,
                    None if text.is_empty() => return AddressEffects::default(),
                    None => text.to_owned(),
                };
                let Some(picked) = self.agent.picked() else {
                    return AddressEffects::default();
                };
                AddressSubmitAction::Ask(ChatRequest {
                    text,
                    pick: picked.to_pick(),
                    pages: self.chat_pages(ChatField::SearchBar),
                    new_tab: self.command_bar.launcher,
                })
            }
        };
        let to_page = matches!(submit, AddressSubmitAction::Navigate { .. });
        let shown = if to_page {
            Changes::EMPTY
        } else {
            self.show_asked_chat(self.command_bar.launcher || self.on_start_page())
        };
        if !matches!(submit, AddressSubmitAction::OpenChat(_)) {
            self.agent.draft.clear();
            self.chat_panel.pages.sent();
        }
        let container = self.command_bar.container.take().filter(|_| to_page);
        AddressEffects {
            changes: self.close_address() | Dirty::Agent.into() | shown,
            submit,
            container,
            notify_address_state: true,
            focus_page: to_page,
            ..AddressEffects::default()
        }
    }
}

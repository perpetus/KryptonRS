//! What the chat offers under its field: ways to connect it at first, then
//! ready questions and the last chats, and with text a way to search instead.

use kr_core::{
    model::{
        agent::{AgentAvailability, AgentChat, ChatRow, ReadyQuestion},
        suggestions::Suggestion,
    },
    presentation::agent::setup_choices,
    state::{agent::AgentState, chat_pages::ChatField, store::Store},
};
use kr_ui::IconRole;

use crate::assistant::setup_text::provider_note;

const LAST_CHATS: usize = 3;
const SEARCHES: usize = 4;

pub(crate) fn chat_rows(store: &Store) -> Vec<Suggestion> {
    let agent = store.agent();
    if agent.needs_setup() {
        return if agent.availability == AgentAvailability::Ready {
            connect_rows(agent)
        } else {
            Vec::new()
        };
    }
    let text = agent.draft.text.trim();
    if text.is_empty() {
        return offers(agent, !store.chat_pages(ChatField::SearchBar).is_empty());
    }
    let words = text.to_lowercase();
    let suggested = agent
        .searches_for(text)
        .take(SEARCHES)
        .map(|search| row(ChatRow::Suggested, search.to_owned(), String::new()));
    let matches = agent
        .chats()
        .iter()
        .filter(|chat| chat.title.to_lowercase().contains(&words))
        .take(LAST_CHATS)
        .map(chat_row);
    let line = text.lines().next().unwrap_or_default();
    let search = kr_i18n::t!("assistant-search-instead", text = line);
    suggested
        .chain(matches)
        .chain([row(ChatRow::Search, search.into(), String::new())])
        .collect()
}

/// What an empty chat beside a page or in a new tab offers.
pub(crate) fn empty_chat_rows(store: &Store) -> Vec<Suggestion> {
    let agent = store.agent();
    if agent.availability != AgentAvailability::Ready {
        Vec::new()
    } else if agent.needs_setup() {
        connect_rows(agent)
    } else {
        offers(agent, store.page_on_screen().is_some())
    }
}

/// Ready questions about a page, and the last chats.
fn offers(agent: &AgentState, page: bool) -> Vec<Suggestion> {
    let questions = page.then(|| {
        [
            (
                ReadyQuestion::SummarizePage,
                kr_i18n::t!("assistant-summarize-page"),
            ),
            (
                ReadyQuestion::StudyCards,
                kr_i18n::t!("assistant-study-cards"),
            ),
        ]
    });
    questions
        .into_iter()
        .flatten()
        .map(|(question, text)| row(ChatRow::Ask(question), text.into(), String::new()))
        .chain(agent.chats().iter().take(LAST_CHATS).map(chat_row))
        .collect()
}

pub(crate) const fn row_icon(row: ChatRow) -> IconRole {
    match row {
        ChatRow::Ask(ReadyQuestion::SummarizePage) => IconRole::Sparkles,
        ChatRow::Ask(ReadyQuestion::StudyCards) => IconRole::BookOpen,
        ChatRow::Open(_) => IconRole::Chat,
        ChatRow::Suggested => IconRole::Search,
        ChatRow::Search => IconRole::Globe,
        ChatRow::Connect(_) => IconRole::PlugPuzzle,
        ChatRow::CancelConnect(_) => IconRole::Close,
    }
}

/// The ways to connect the assistant. While one is at work, only a way out: the
/// line under the question says how far it is.
fn connect_rows(agent: &AgentState) -> Vec<Suggestion> {
    if let Some(provider) = agent.connecting() {
        let cancel = kr_i18n::t!("assistant-setup-stop", name = provider.name.as_str());
        let row = row(
            ChatRow::CancelConnect(provider.id),
            cancel.into(),
            String::new(),
        );
        return vec![row];
    }
    setup_choices(agent)
        .into_iter()
        .map(|choice| {
            let provider = choice.provider;
            let name = provider.name.as_str();
            let text = if choice.installed {
                kr_i18n::t!("assistant-connect-installed", name = name)
            } else {
                kr_i18n::t!("assistant-connect-sign-in", name = name)
            };
            let note = provider_note(provider);
            Suggestion {
                provider: Some(Box::new(provider.mark())),
                ..row(ChatRow::Connect(provider.id), text.into(), note.into())
            }
        })
        .collect()
}

fn chat_row(chat: &AgentChat) -> Suggestion {
    row(
        ChatRow::Open(chat.id),
        chat.title.clone(),
        chat.detail.clone(),
    )
}

fn row(chat: ChatRow, contents: String, description: String) -> Suggestion {
    Suggestion {
        contents,
        description,
        chat: Some(chat),
        ..Suggestion::default()
    }
}

//! The assistant as this window knows it, and the question being written.

use crate::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId, PrivacyFeatureId, TabId},
    },
    model::{
        address::{AddressSelection, address_text_length},
        agent::{
            AgentAvailability, AgentChat, AgentChoice, AgentModel, AgentOption, AgentProvider,
            AgentProviderFlag, AgentStatus, AgentSuggestion, ModelPick, VisualAnswers,
        },
        agent_permissions::PermissionLevel,
        agent_programs::{AgentProgram, HandOver, ProgramConnection},
        agent_requests::AgentRequest,
    },
};

/// A question that hasn't been sent. It never leaves the interface.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatDraft {
    pub text: String,
    pub selection: AddressSelection,
    /// Rises when something other than typing changes the text.
    pub revision: u64,
    /// The search text that last came along from the search bar.
    brought: String,
}

impl ChatDraft {
    /// Takes over what was typed in the search bar. The same text comes along
    /// only once, so that an edited question isn't lost on a way back.
    pub(crate) fn bring(&mut self, typed: &str) {
        if typed.trim().is_empty() || typed == self.brought {
            return;
        }
        typed.clone_into(&mut self.brought);
        self.set(typed.to_owned());
    }

    /// Records typing.
    pub(crate) fn edit(&mut self, text: String, selection: AddressSelection) {
        self.text = text;
        self.selection = selection;
    }

    /// Replaces the text with the caret at its end.
    pub(crate) fn set(&mut self, text: String) {
        let end = address_text_length(text.as_bytes(), None).unwrap_or_default();
        self.text = text;
        self.selection = AddressSelection {
            start: end,
            end,
            composing: false,
        };
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn clear(&mut self) {
        self.brought.clear();
        self.set(String::new());
    }
}

/// The provider, model and effort that the next question goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickedModel<'a> {
    pub provider: &'a AgentProvider,
    pub model: &'a AgentModel,
    pub effort: Option<&'a AgentChoice>,
}

impl PickedModel<'_> {
    #[must_use]
    pub fn to_pick(self) -> ModelPick {
        ModelPick {
            provider: self.provider.id,
            model: self.model.id.clone(),
            effort: self.effort.map(|effort| effort.id.clone()),
        }
    }
}

/// The assistant's records and the user's choices for the next question.
#[derive(Debug, Default)]
pub struct AgentState {
    pub availability: AgentAvailability,
    /// The optional feature that turns the assistant on. A browser without the
    /// assistant has none.
    pub switch: Option<PrivacyFeatureId>,
    pub status: AgentStatus,
    /// 0 to 100 while the assistant's parts download.
    pub progress: Option<u8>,
    pub error: String,
    pub options: Flags<AgentOption>,
    pub visual_answers: VisualAnswers,
    /// What chats may do by themselves. Nothing in a browser without levels.
    pub permission: Option<PermissionLevel>,
    /// The days that chats are kept, or zero for good.
    pub delete_after: u32,
    /// The title of the chat on screen.
    pub title: String,
    /// The chat on screen.
    pub chat: Option<AgentRecordId>,
    /// What answers in it.
    pub chat_provider: Option<AgentProviderId>,
    /// The model that the browser last used for it.
    pub chat_model: String,
    /// What the user should know about the chat, in the browser's words.
    pub notice: String,
    /// The new tab page that the chat fills.
    pub chat_tab: Option<TabId>,
    /// What the search engine suggested for `search_text`.
    pub(crate) searches: Vec<String>,
    pub(crate) search_text: String,
    /// What to ask next in the chat on screen, the best first.
    pub(crate) suggestions: Vec<AgentSuggestion>,
    /// What waits for the user's answer, the oldest first.
    pub(crate) requests: Vec<AgentRequest>,
    /// The card that hands the chat's task to a program.
    pub(crate) hand_over: Option<HandOver>,
    /// The programs that use the browser now, the oldest first.
    pub(crate) connections: Vec<ProgramConnection>,
    /// The programs that can use the browser, for the settings.
    pub(crate) programs: Vec<AgentProgram>,
    /// In the browser's order.
    providers: Vec<AgentProvider>,
    /// The newest first.
    chats: Vec<AgentChat>,
    /// The user's last choice in this profile.
    pick: Option<ModelPick>,
    /// The choice that the browser last reported.
    saved_pick: Option<ModelPick>,
    pub draft: ChatDraft,
}

impl AgentState {
    /// What the search engine suggests while `text` stands in a chat field.
    /// The last answer stays until the next one is there.
    pub fn searches_for<'a>(&'a self, text: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        let typed = text.trim().to_lowercase();
        let asked = self.search_text.trim().to_lowercase();
        let fits = !typed.is_empty() && (typed.starts_with(&asked) || asked.starts_with(&typed));
        self.searches
            .iter()
            .filter(move |search| fits && search.to_lowercase() != typed)
            .map(String::as_str)
    }

    #[must_use]
    pub fn providers(&self) -> &[AgentProvider] {
        &self.providers
    }

    #[must_use]
    pub fn provider(&self, id: AgentProviderId) -> Option<&AgentProvider> {
        self.providers.iter().find(|provider| provider.id == id)
    }

    /// Saved chats, the last used first.
    #[must_use]
    pub fn chats(&self) -> &[AgentChat] {
        &self.chats
    }

    #[must_use]
    pub fn suggestions(&self) -> &[AgentSuggestion] {
        &self.suggestions
    }

    /// What the chat waits for.
    pub fn chat_requests(&self) -> impl Iterator<Item = &AgentRequest> {
        self.requests
            .iter()
            .filter(|request| request.connection.is_none())
    }

    /// What programs outside of the browser wait for.
    pub fn program_requests(&self) -> impl Iterator<Item = &AgentRequest> {
        self.requests
            .iter()
            .filter(|request| request.connection.is_some())
    }

    #[must_use]
    pub fn programs(&self) -> &[AgentProgram] {
        &self.programs
    }

    #[must_use]
    pub const fn hand_over(&self) -> Option<&HandOver> {
        self.hand_over.as_ref()
    }

    #[must_use]
    pub fn connections(&self) -> &[ProgramConnection] {
        &self.connections
    }

    /// Whether the assistant is turned on in this window.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        !matches!(self.availability, AgentAvailability::Off)
    }

    /// Whether this browser has the assistant, turned on or off.
    #[must_use]
    pub const fn offered(&self) -> bool {
        self.switch.is_some()
    }

    /// The provider that the user is connecting.
    #[must_use]
    pub fn connecting(&self) -> Option<&AgentProvider> {
        self.providers
            .iter()
            .find(|provider| provider.setup.running())
    }

    /// Whether the user still has to connect a provider.
    #[must_use]
    pub fn needs_setup(&self) -> bool {
        self.enabled() && !self.providers.iter().any(AgentProvider::ready)
    }

    /// Whether the program of the chosen provider has yet to say which models it
    /// has. Another provider never answers in its place.
    #[must_use]
    pub fn awaits_choice(&self) -> bool {
        self.pick
            .as_ref()
            .and_then(|pick| self.provider(pick.provider))
            .is_some_and(AgentProvider::being_checked)
    }

    /// What the next question goes to: the last choice while it exists, and
    /// otherwise what the browser recommends.
    #[must_use]
    pub fn picked(&self) -> Option<PickedModel<'_>> {
        if self.awaits_choice() {
            return None;
        }
        let chosen = self.pick.as_ref();
        let provider = chosen
            .and_then(|pick| self.provider(pick.provider))
            .filter(|provider| provider.ready());
        let kept = provider.is_some();
        let provider = provider
            .or_else(|| {
                self.providers.iter().find(|provider| {
                    provider.ready() && provider.flags.has(AgentProviderFlag::Default)
                })
            })
            .or_else(|| self.providers.iter().find(|provider| provider.ready()))?;
        let chosen = chosen.filter(|_| kept);
        let model = provider.model(chosen.map(|pick| pick.model.as_str()))?;
        Some(PickedModel {
            provider,
            model,
            effort: model.effort(chosen.and_then(|pick| pick.effort.as_deref())),
        })
    }

    /// The model for the next message of the chat on screen. A chat stays with
    /// its provider, so another provider's choice waits for the next chat.
    #[must_use]
    pub fn chat_model(&self) -> Option<PickedModel<'_>> {
        let picked = self.picked();
        let Some(provider) = self
            .chat
            .and(self.chat_provider)
            .and_then(|id| self.provider(id))
            .filter(|provider| provider.ready())
        else {
            return picked;
        };
        if picked.is_some_and(|picked| picked.provider.id == provider.id) {
            return picked;
        }
        let model = provider.model(Some(&self.chat_model))?;
        Some(PickedModel {
            provider,
            model,
            effort: model.effort(None),
        })
    }

    pub(crate) fn set_pick(&mut self, pick: Option<ModelPick>) -> bool {
        let changed = self.pick != pick;
        self.pick = pick;
        changed
    }

    /// Follows the choice that the browser remembers. A report that repeats the
    /// last one can be older than what the user just picked.
    pub(crate) fn restore_pick(&mut self, saved: Option<ModelPick>) -> bool {
        if self.saved_pick == saved {
            return false;
        }
        self.saved_pick.clone_from(&saved);
        self.set_pick(saved)
    }

    pub(crate) fn upsert_provider(&mut self, provider: AgentProvider) -> bool {
        match self.providers.iter_mut().find(|row| row.id == provider.id) {
            Some(row) if *row == provider => return false,
            Some(row) => *row = provider,
            None => self.providers.push(provider),
        }
        self.providers.sort_by_key(|row| row.order);
        true
    }

    pub(crate) fn model_mut(
        &mut self,
        provider: AgentProviderId,
        model: &str,
    ) -> Option<&mut AgentModel> {
        let provider = self.providers.iter_mut().find(|row| row.id == provider)?;
        provider.models.iter_mut().find(|row| row.id == model)
    }

    pub(crate) fn remove_provider(&mut self, id: AgentProviderId) -> bool {
        let before = self.providers.len();
        self.providers.retain(|row| row.id != id);
        self.providers.len() != before
    }

    pub(crate) fn upsert_chat(&mut self, chat: AgentChat) -> bool {
        match self.chats.iter_mut().find(|row| row.id == chat.id) {
            Some(row) if *row == chat => return false,
            Some(row) => *row = chat,
            None => self.chats.push(chat),
        }
        self.chats.sort_by_key(|row| std::cmp::Reverse(row.updated));
        true
    }

    pub(crate) fn remove_chat(&mut self, id: AgentRecordId) -> bool {
        let before = self.chats.len();
        self.chats.retain(|row| row.id != id);
        self.chats.len() != before
    }
}

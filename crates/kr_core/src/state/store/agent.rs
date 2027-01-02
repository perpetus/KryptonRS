//! What the browser publishes about the assistant, and the model choice.

use crate::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId, PrivacyFeatureId, TabId},
    },
    model::{
        agent::{
            AgentAvailability, AgentChat, AgentCommand, AgentOption, AgentProvider, AgentStatus,
            AgentSuggestion, ModelPick, VisualAnswers,
        },
        agent_permissions::PermissionLevel,
        agent_requests::AgentRequest,
    },
    state::{
        agent::AgentState,
        store::{Changes, Dirty, Store, change},
    },
};

/// The assistant's state as a whole, published in one call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentUpdate {
    pub availability: AgentAvailability,
    /// The optional feature that turns the assistant on.
    pub switch: Option<PrivacyFeatureId>,
    pub status: AgentStatus,
    /// 0 to 100 while the assistant's parts download.
    pub progress: Option<u8>,
    pub error: String,
    pub options: Flags<AgentOption>,
    pub visual_answers: VisualAnswers,
    pub permission: Option<PermissionLevel>,
    /// Days, or zero for good.
    pub delete_after: u32,
    pub title: String,
    /// The chat on screen, what answers in it and with which model.
    pub chat: Option<AgentRecordId>,
    pub chat_provider: Option<AgentProviderId>,
    pub chat_model: String,
    pub notice: String,
    pub chat_tab: Option<TabId>,
    /// The width of the chat beside the page, where the user changed it.
    pub chat_width: Option<u32>,
    /// The choice that the profile remembers.
    pub next: Option<ModelPick>,
    /// What the search engine suggested for `search_text`.
    pub searches: Vec<String>,
    pub search_text: String,
}

impl Store {
    /// The assistant, its providers and the question being written.
    #[must_use]
    pub const fn agent(&self) -> &AgentState {
        &self.agent
    }

    #[must_use]
    pub fn set_agent_state(&mut self, update: AgentUpdate) -> Changes {
        let agent = &mut self.agent;
        let changed = agent.availability != update.availability
            || agent.switch != update.switch
            || agent.delete_after != update.delete_after
            || agent.status != update.status
            || agent.progress != update.progress
            || agent.error != update.error
            || agent.options != update.options
            || agent.visual_answers != update.visual_answers
            || agent.permission != update.permission
            || agent.title != update.title
            || agent.chat != update.chat
            || agent.chat_provider != update.chat_provider
            || agent.chat_model != update.chat_model
            || agent.notice != update.notice
            || agent.chat_tab != update.chat_tab
            || agent.searches != update.searches;
        agent.availability = update.availability;
        agent.switch = update.switch;
        agent.delete_after = update.delete_after;
        agent.status = update.status;
        agent.progress = update.progress;
        agent.error = update.error;
        agent.options = update.options;
        agent.visual_answers = update.visual_answers;
        agent.permission = update.permission;
        agent.title = update.title;
        agent.chat = update.chat;
        agent.chat_provider = update.chat_provider;
        agent.chat_model = update.chat_model;
        agent.notice = update.notice;
        agent.chat_tab = update.chat_tab;
        agent.searches = update.searches;
        agent.search_text = update.search_text;
        let picked = agent.restore_pick(update.next);
        let resized = self.restore_chat_width(update.chat_width);
        change(Dirty::Agent, changed || picked || resized)
    }

    #[must_use]
    pub fn upsert_agent_provider(&mut self, provider: AgentProvider) -> Changes {
        change(Dirty::Agent, self.agent.upsert_provider(provider))
    }

    #[must_use]
    pub fn remove_agent_provider(&mut self, id: AgentProviderId) -> Changes {
        change(Dirty::Agent, self.agent.remove_provider(id))
    }

    #[must_use]
    pub fn upsert_agent_chat(&mut self, chat: AgentChat) -> Changes {
        change(Dirty::Agent, self.agent.upsert_chat(chat))
    }

    #[must_use]
    pub fn remove_agent_chat(&mut self, id: AgentRecordId) -> Changes {
        change(Dirty::Agent, self.agent.remove_chat(id))
    }

    #[must_use]
    pub fn upsert_agent_request(&mut self, request: AgentRequest) -> Changes {
        let requests = &mut self.agent.requests;
        match requests.iter_mut().find(|row| row.id == request.id) {
            Some(row) if *row == request => return Changes::EMPTY,
            Some(row) => *row = request,
            None => requests.push(request),
        }
        Dirty::Agent.into()
    }

    #[must_use]
    pub fn remove_agent_request(&mut self, id: AgentRecordId) -> Changes {
        let requests = &mut self.agent.requests;
        let before = requests.len();
        requests.retain(|row| row.id != id);
        let changed = requests.len() != before;
        change(Dirty::Agent, changed)
    }

    /// Replaces what the shown chat offers to ask next.
    #[must_use]
    pub fn set_agent_suggestions(&mut self, suggestions: Vec<AgentSuggestion>) -> Changes {
        let changed = self.agent.suggestions != suggestions;
        self.agent.suggestions = suggestions;
        change(Dirty::Agent, changed)
    }

    /// Sends the next question to `model`. The effort stays where the model
    /// has the same level. Returns the whole choice for the browser to save.
    pub fn choose_model(&mut self, provider: AgentProviderId, model: &str) -> Option<ModelPick> {
        let effort = self
            .agent
            .picked()
            .and_then(|picked| picked.effort)
            .map(|effort| effort.id.clone());
        let row = self
            .agent
            .provider(provider)
            .filter(|provider| provider.ready())?
            .models
            .iter()
            .find(|row| row.id == model)?;
        let pick = ModelPick {
            provider,
            model: row.id.clone(),
            effort: row
                .effort(effort.as_deref())
                .map(|effort| effort.id.clone()),
        };
        self.agent.set_pick(Some(pick.clone())).then_some(pick)
    }

    /// Keeps a model among the favourites, or takes it out. The browser saves
    /// that, and reports the provider again.
    pub fn keep_favorite(
        &mut self,
        provider: AgentProviderId,
        model: &str,
        keep: bool,
    ) -> Option<AgentCommand> {
        let row = self.agent.model_mut(provider, model)?;
        if std::mem::replace(&mut row.favorite, keep) == keep {
            return None;
        }
        Some(AgentCommand::KeepFavorite {
            provider,
            model: model.to_owned(),
            keep,
        })
    }

    /// Changes what chats may do by themselves, where the browser has levels.
    pub fn choose_permission(&mut self, level: PermissionLevel) -> Option<AgentCommand> {
        let current = self.agent.permission.as_mut()?;
        if std::mem::replace(current, level) == level {
            return None;
        }
        Some(AgentCommand::SetPermissionLevel(level))
    }

    /// Sends the next question to `pick`, whose model gives an answer that
    /// much thought.
    pub fn choose_effort(&mut self, pick: ModelPick) -> Option<ModelPick> {
        let model = self
            .agent
            .provider(pick.provider)
            .filter(|provider| provider.ready())?
            .models
            .iter()
            .find(|model| model.id == pick.model)?;
        let offered = |effort: &String| model.efforts.iter().any(|row| row.id == *effort);
        if !pick.effort.as_ref().is_some_and(offered) {
            return None;
        }
        self.agent.set_pick(Some(pick.clone())).then_some(pick)
    }
}

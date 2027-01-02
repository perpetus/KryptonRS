//! The session's side of the assistant: chat mode of the search bar, and the
//! model for the next question.

use std::rc::Rc;

use gpui::Context;
use kr_core::{
    core::ids::{AgentProviderId, TabId},
    model::{
        address::AddressSelection,
        agent::{AgentCommand, ModelPick},
        agent_permissions::PermissionLevel,
        navigation::Disposition,
    },
    state::store::{AddressEffects, Changes, ChatStep, Dirty},
};

use super::ShellSession;
use crate::{address::effects::dispatch_address_effects, command_bar::chat_rows::chat_rows};

impl ShellSession {
    /// Turns the open search bar into a chat with what was typed.
    pub fn open_chat(&mut self, cx: &mut Context<Self>) {
        let effects = self.store.open_chat();
        self.finish_chat_switch(effects, cx);
    }

    /// Goes back to the search. The question stays a draft.
    pub(crate) fn leave_chat(&mut self, cx: &mut Context<Self>) {
        let snapshots = self.browser.supports_suggestion_snapshots();
        let effects = self.store.leave_chat(snapshots);
        self.finish_chat_switch(effects, cx);
    }

    fn finish_chat_switch(&mut self, effects: AddressEffects, cx: &mut Context<Self>) {
        if effects.changes.is_empty() {
            return;
        }
        self.apply_changes(effects.changes, cx);
        dispatch_address_effects(self, effects, cx);
    }

    /// Records typing in the chat field.
    pub(crate) fn edit_chat(
        &mut self,
        text: String,
        selection: AddressSelection,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.edit_chat(text, selection);
        if !changes.is_empty() {
            let text = self.store.agent().draft.text.trim().to_owned();
            self.suggest_searches(text, cx);
            self.refresh_chat_rows();
            self.apply_changes(changes, cx);
        }
    }

    /// Follows the search bar into a chat, whatever turned it into one.
    pub(super) fn follow_chat(&mut self, changes: Changes, cx: &mut Context<Self>) {
        let chatting = self.store.command_bar().chatting();
        if std::mem::replace(&mut self.chatting, chatting) != chatting {
            if chatting {
                self.assistant_command(AgentCommand::Prepare, cx);
            }
            let text = if chatting {
                self.store.agent().draft.text.trim().to_owned()
            } else {
                String::new()
            };
            self.suggest_searches(text, cx);
        }
        if changes.has(Dirty::Agent) {
            self.refresh_chat_rows();
        }
    }

    /// Lets the search engine suggest something for the text of a chat field.
    pub(super) fn suggest_searches(&mut self, text: String, cx: &mut Context<Self>) {
        if self.searched != text {
            self.searched.clone_from(&text);
            self.assistant_command(AgentCommand::SuggestSearches(text), cx);
        }
    }

    /// Lists again what the chat offers under its field.
    fn refresh_chat_rows(&mut self) {
        if self.store.command_bar().chatting() {
            let rows = chat_rows(&self.store);
            self.store.set_chat_rows(rows);
        }
    }

    pub(crate) fn step_chat_row(&mut self, step: ChatStep, cx: &mut Context<Self>) {
        let changes = self.store.step_chat_row(step);
        self.apply_changes(changes, cx);
    }

    /// Sends the question, whatever row is highlighted.
    pub(crate) fn send_question(&mut self, cx: &mut Context<Self>) {
        let effects = self
            .store
            .submit_command(None, Disposition::CurrentTab, false);
        self.finish_chat_switch(effects, cx);
    }

    /// Brings a tab along with the next question, or leaves it out.
    pub(crate) fn bring_page(&mut self, tab: TabId, bring: bool, cx: &mut Context<Self>) {
        let changes = if bring {
            self.store.bring_page(tab)
        } else {
            self.store.leave_out_page(tab)
        };
        self.apply_changes(changes, cx);
    }

    /// Sends the next questions to `model`.
    pub(crate) fn choose_model(
        &mut self,
        provider: AgentProviderId,
        model: &str,
        cx: &mut Context<Self>,
    ) {
        let pick = self.store.choose_model(provider, model);
        self.save_model_pick(pick, cx);
    }

    /// Changes how much thought the model gives to an answer.
    pub(crate) fn choose_effort(&mut self, pick: ModelPick, cx: &mut Context<Self>) {
        let pick = self.store.choose_effort(pick);
        self.save_model_pick(pick, cx);
    }

    fn save_model_pick(&mut self, pick: Option<ModelPick>, cx: &mut Context<Self>) {
        self.save_choice(pick.map(AgentCommand::SetNextModel), cx);
    }

    /// Keeps a model among the favourites, or takes it out.
    pub(crate) fn keep_favorite(
        &mut self,
        provider: AgentProviderId,
        model: &str,
        keep: bool,
        cx: &mut Context<Self>,
    ) {
        let command = self.store.keep_favorite(provider, model, keep);
        self.save_choice(command, cx);
    }

    /// Changes what chats may do by themselves.
    pub(crate) fn choose_permission(&mut self, level: PermissionLevel, cx: &mut Context<Self>) {
        let command = self.store.choose_permission(level);
        self.save_choice(command, cx);
    }

    fn save_choice(&mut self, command: Option<AgentCommand>, cx: &mut Context<Self>) {
        if let Some(command) = command {
            self.apply_changes(Dirty::Agent.into(), cx);
            self.assistant_command(command, cx);
        }
    }

    /// Asks the browser's assistant for something, after this update.
    pub(crate) fn assistant_command(&self, command: AgentCommand, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.assistant_command(command, cx));
    }
}

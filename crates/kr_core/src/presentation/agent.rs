//! How the assistant's choices read on the cards that ask for them.

use crate::{
    model::agent::{AgentProvider, AgentProviderFlag},
    state::agent::AgentState,
};

/// One way to connect the assistant, on the card that asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetupChoice<'a> {
    pub provider: &'a AgentProvider,
    /// The program is on this computer already.
    pub installed: bool,
}

/// The ways to connect the assistant. What is on this computer already comes
/// first.
#[must_use]
pub fn setup_choices(agent: &AgentState) -> Vec<SetupChoice<'_>> {
    let mut choices = agent
        .providers()
        .iter()
        .map(|provider| SetupChoice {
            provider,
            installed: provider.flags.has(AgentProviderFlag::Installed),
        })
        .collect::<Vec<_>>();
    choices.sort_by_key(|choice| !choice.installed);
    choices
}

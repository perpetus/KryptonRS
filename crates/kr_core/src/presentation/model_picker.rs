//! What the menu behind the model button lists: the providers, and the models
//! of the chosen one or the ones that match a search.

use crate::{
    core::ids::AgentProviderId,
    model::agent::{AgentModel, AgentProvider},
    state::agent::{AgentState, PickedModel},
};

/// A provider with more models than this shows only the first few.
const LONG_LIST: usize = 8;
const FIRST_MODELS: usize = 6;

/// What the chosen model is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerScope {
    /// The next question from the search bar.
    Question,
    /// The next message of the shown chat, which stays with its provider.
    Chat,
}

/// Where the listed models come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerSource {
    Favorites,
    Provider(AgentProviderId),
}

/// What the user looks at in the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerView {
    pub scope: PickerScope,
    pub source: PickerSource,
    pub search: String,
    /// The whole list of a provider with many models.
    pub expanded: bool,
}

impl PickerView {
    /// Starts with the favourites where there are any, and otherwise with the
    /// provider in use. Nothing while no provider can answer.
    #[must_use]
    pub fn new(agent: &AgentState, scope: PickerScope) -> Option<Self> {
        let picked = picked(agent, scope)?;
        let kept = fixed_provider(agent, scope, picked);
        let favorites = agent
            .providers()
            .iter()
            .filter(|provider| provider.ready() && kept.is_none_or(|id| id == provider.id))
            .any(|provider| provider.models.iter().any(|model| model.favorite));
        Some(Self {
            scope,
            source: if favorites {
                PickerSource::Favorites
            } else {
                PickerSource::Provider(picked.provider.id)
            },
            search: String::new(),
            expanded: false,
        })
    }
}

/// A provider that can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerProvider<'a> {
    pub provider: &'a AgentProvider,
    /// The shown chat can go on with it.
    pub offered: bool,
}

/// A model in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerModel<'a> {
    pub provider: &'a AgentProvider,
    pub model: &'a AgentModel,
    pub current: bool,
}

/// The menu's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPicker<'a> {
    pub picked: PickedModel<'a>,
    /// In the browser's order.
    pub providers: Vec<PickerProvider<'a>>,
    pub models: Vec<PickerModel<'a>>,
    /// The list is long enough to show only its first models.
    pub expandable: bool,
}

fn picked(agent: &AgentState, scope: PickerScope) -> Option<PickedModel<'_>> {
    match scope {
        PickerScope::Question => agent.picked(),
        PickerScope::Chat => agent.chat_model(),
    }
}

/// The provider that the shown chat has to stay with.
fn fixed_provider(
    agent: &AgentState,
    scope: PickerScope,
    picked: PickedModel<'_>,
) -> Option<AgentProviderId> {
    let chat = agent.chat.and(agent.chat_provider);
    chat.filter(|id| scope == PickerScope::Chat && *id == picked.provider.id)
}

/// Whether every word of `search` is in the model's or its provider's name.
fn matches(provider: &AgentProvider, model: &AgentModel, search: &str) -> bool {
    let text = format!("{} {} {}", provider.name, model.name, model.id).to_lowercase();
    search.split_whitespace().all(|word| text.contains(word))
}

/// Nothing while no provider can answer.
#[must_use]
pub fn present_model_picker<'a>(
    agent: &'a AgentState,
    view: &PickerView,
) -> Option<ModelPicker<'a>> {
    let picked = picked(agent, view.scope)?;
    let kept = fixed_provider(agent, view.scope, picked);
    let providers = agent
        .providers()
        .iter()
        .filter(|provider| provider.ready())
        .map(|provider| PickerProvider {
            provider,
            offered: kept.is_none_or(|id| id == provider.id),
        })
        .collect::<Vec<_>>();
    let search = view.search.trim().to_lowercase();
    let mut models = providers
        .iter()
        .filter(|row| row.offered)
        .flat_map(|row| {
            let provider = row.provider;
            provider.models.iter().map(move |model| PickerModel {
                provider,
                model,
                current: provider.id == picked.provider.id && model.id == picked.model.id,
            })
        })
        .filter(|row| {
            if search.is_empty() {
                match view.source {
                    PickerSource::Favorites => row.model.favorite,
                    PickerSource::Provider(id) => row.provider.id == id,
                }
            } else {
                matches(row.provider, row.model, &search)
            }
        })
        .collect::<Vec<_>>();
    let listed = search.is_empty() && view.source != PickerSource::Favorites;
    let expandable = listed && models.len() > LONG_LIST;
    if expandable && !view.expanded {
        let mut shown = 0;
        models.retain(|row| {
            shown += 1;
            shown <= FIRST_MODELS || row.current || row.model.favorite
        });
    }
    Some(ModelPicker {
        picked,
        providers,
        models,
        expandable,
    })
}

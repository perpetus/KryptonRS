//! What the menu shows, as the browser last reported it.

use gpui::{Pixels, SharedString, Size, px, size};
use kr_core::{
    core::ids::AgentProviderId,
    model::{agent::ModelPick, agent_permissions::PermissionLevel},
    presentation::model_picker::{PickerSource, PickerView, present_model_picker},
    state::agent::AgentState,
};
use kr_ui::tokens::model_picker::MODEL_PICKER;

use super::Spot;
use crate::assistant::provider_tile::ProviderTile;

/// Models that a shortcut reaches.
const SHORTCUTS: usize = 9;

pub(super) struct Provider {
    pub id: AgentProviderId,
    pub name: SharedString,
    pub tile: ProviderTile,
    /// The shown chat can go on with it.
    pub offered: bool,
}

pub(super) struct Model {
    pub provider: AgentProviderId,
    pub id: String,
    pub name: SharedString,
    pub tile: ProviderTile,
    pub shortcut: Option<SharedString>,
    pub current: bool,
    pub favorite: bool,
}

pub(super) struct Effort {
    pub id: String,
    pub name: SharedString,
    pub current: bool,
    pub is_default: bool,
}

pub(super) struct Content {
    pub providers: Vec<Provider>,
    pub models: Vec<Model>,
    /// The levels of the chosen model, and its name.
    pub efforts: Vec<Effort>,
    pub model_name: SharedString,
    /// The list has more models than it shows at first.
    pub expandable: bool,
    /// What chats may do. Nothing in a browser without levels.
    pub level: Option<PermissionLevel>,
    pick: ModelPick,
}

impl Content {
    /// Nothing while no provider can answer.
    pub(super) fn of(agent: &AgentState, view: &PickerView) -> Option<Self> {
        let menu = present_model_picker(agent, view)?;
        let picked = menu.picked;
        let providers = menu.providers.iter().map(|row| Provider {
            id: row.provider.id,
            name: row.provider.name.clone().into(),
            tile: ProviderTile::of(row.provider),
            offered: row.offered,
        });
        let models = menu.models.iter().enumerate().map(|(place, row)| Model {
            provider: row.provider.id,
            id: row.model.id.clone(),
            name: row.model.name.clone().into(),
            tile: ProviderTile::of(row.provider),
            shortcut: (place < SHORTCUTS)
                .then(|| kr_i18n::t!("assistant-model-shortcut", number = place + 1)),
            current: row.current,
            favorite: row.model.favorite,
        });
        let efforts = picked.model.efforts.iter().map(|effort| Effort {
            id: effort.id.clone(),
            name: effort.name.clone().into(),
            current: Some(effort) == picked.effort,
            is_default: effort.is_default,
        });
        Some(Self {
            providers: providers.collect(),
            models: models.collect(),
            efforts: efforts.collect(),
            model_name: picked.model.name.clone().into(),
            expandable: menu.expandable,
            level: agent.permission,
            pick: picked.to_pick(),
        })
    }

    /// The chosen model with another level of reasoning.
    pub(super) fn pick_with(&self, effort: &Effort) -> ModelPick {
        ModelPick {
            effort: Some(effort.id.clone()),
            ..self.pick.clone()
        }
    }

    pub(super) fn has(&self, spot: Spot) -> bool {
        match spot {
            Spot::Favorites | Spot::AddProvider => true,
            Spot::Provider(place) => place < self.providers.len(),
            Spot::Model(place) => place < self.models.len(),
            Spot::More => self.expandable,
            Spot::Effort(place) => place < self.efforts.len(),
            Spot::Permissions | Spot::Level(_) | Spot::HandOver => self.level.is_some(),
        }
    }

    /// What a control without text says.
    pub(super) fn tooltip(&self, spot: Spot) -> Option<SharedString> {
        match spot {
            Spot::Favorites => Some(kr_i18n::t!("assistant-favorites")),
            Spot::AddProvider => Some(kr_i18n::t!("assistant-add-provider")),
            Spot::Provider(place) => {
                let row = self.providers.get(place)?;
                Some(if row.offered {
                    row.name.clone()
                } else {
                    kr_i18n::t!("assistant-provider-other-chat", name = row.name.as_ref())
                })
            }
            Spot::Model(_)
            | Spot::More
            | Spot::Effort(_)
            | Spot::Permissions
            | Spot::Level(_)
            | Spot::HandOver => None,
        }
    }

    /// The list that a button of the strip shows.
    pub(super) fn source(&self, spot: Spot) -> Option<PickerSource> {
        if spot == Spot::Favorites {
            return Some(PickerSource::Favorites);
        }
        let mut rows = self.providers.iter().enumerate();
        rows.find(|(place, row)| row.offered && spot == Spot::Provider(*place))
            .map(|(_, row)| PickerSource::Provider(row.id))
    }
}

/// The menu keeps its size while it's open, so it fits the longest list.
pub(super) fn extent(agent: &AgentState, efforts: bool, footer: bool) -> Size<Pixels> {
    let sizes = MODEL_PICKER;
    let ready = || agent.providers().iter().filter(|provider| provider.ready());
    let models = ready().map(|provider| provider.models.len()).max();
    let levels = ready()
        .flat_map(|provider| &provider.models)
        .map(|model| model.efforts.len())
        .max();
    let rows = models
        .max(levels)
        .unwrap_or_default()
        .clamp(sizes.minimum_rows, sizes.maximum_rows);
    #[expect(clippy::cast_precision_loss, reason = "at most a few rows")]
    let rows = rows as f32;
    let list = sizes.heading_height + sizes.column_padding * 2.0 + sizes.row_height * rows;
    // The favourites and the button that adds one stand among the providers.
    #[expect(clippy::cast_precision_loss, reason = "far fewer than an f32 counts")]
    let cells = (ready().count() + 2) as f32;
    let strip = (sizes.provider_size + sizes.provider_gap) * cells + sizes.column_padding * 2.0;
    let width = sizes.providers_width
        + sizes.models_width
        + if efforts {
            sizes.efforts_width
        } else {
            px(0.0)
        };
    let bottom = if footer { sizes.footer_height } else { px(0.0) };
    size(width, list.max(strip) + bottom)
}

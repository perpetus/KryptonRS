//! Applies the container chosen for a Space once the browser has created it.

use std::collections::HashSet;

use crate::{
    core::ids::SpaceId,
    model::{
        containers::ContainerKey,
        space::{Space, SpaceProfileStatus},
    },
    state::{containers::ContainerState, workspaces::WorkspacesState},
};

/// A new Space the browser hasn't reported yet, and the default it should get.
#[derive(Debug)]
pub struct PendingContainerDefault {
    origin: Option<SpaceId>,
    choice: ContainerKey,
    draft: Space,
    existing: HashSet<SpaceId>,
    candidate: Option<SpaceId>,
}

/// What to do after a change to the Spaces or containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerFollowUp {
    Wait,
    Cancel,
    /// The Space exists, is selected, and uses the expected profile.
    Apply(SpaceId),
}

impl PendingContainerDefault {
    /// Remembers the Spaces that exist before the browser creates `draft`.
    #[must_use]
    pub fn new(choice: ContainerKey, draft: Space, spaces: &WorkspacesState) -> Self {
        Self {
            origin: spaces.active(),
            choice,
            draft,
            existing: spaces
                .spaces()
                .iter()
                .filter_map(|space| space.id)
                .collect(),
            candidate: None,
        }
    }

    #[must_use]
    pub const fn choice(&self) -> &ContainerKey {
        &self.choice
    }

    /// Checks the browser's Spaces for the one it created. Anything that
    /// doesn't match the request cancels the follow-up.
    pub fn reconcile(
        &mut self,
        spaces: &WorkspacesState,
        containers: &ContainerState,
    ) -> ContainerFollowUp {
        if containers
            .find(self.choice.profile, &self.choice.id)
            .is_none()
        {
            return ContainerFollowUp::Cancel;
        }
        let mut created = spaces
            .spaces()
            .iter()
            .filter(|space| space.id.is_some_and(|id| !self.existing.contains(&id)));
        let candidate = created.next();
        let matches = candidate.is_none_or(|space| {
            space.name == self.draft.name
                && space.glyph == self.draft.glyph
                && space.color == self.draft.color
        });
        let candidate = candidate.and_then(|space| space.id);
        let active = spaces.active();
        if !matches
            || created.next().is_some()
            || (self.candidate.is_some() && self.candidate != candidate)
            || (active != self.origin && active != candidate)
        {
            return ContainerFollowUp::Cancel;
        }
        self.candidate = candidate;
        let Some(space) = candidate.filter(|&space| active == Some(space)) else {
            return ContainerFollowUp::Wait;
        };
        let Some(profile) = spaces.find_profile(space) else {
            return ContainerFollowUp::Wait;
        };
        if profile.status == SpaceProfileStatus::Ready
            && profile.profile == Some(self.choice.profile)
        {
            ContainerFollowUp::Apply(space)
        } else {
            ContainerFollowUp::Cancel
        }
    }
}

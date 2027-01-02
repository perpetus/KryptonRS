//! Space actions.

use super::{
    CommandSpec,
    HookPolicy::{Interceptable, ObserveOnly},
    spec,
};
use crate::core::ids::SpaceId;

/// Space selection and ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceAction {
    Select(SpaceId),
    Move { space: SpaceId, index: usize },
}

pub const SELECT: CommandSpec = spec("spaces.select", Interceptable);

impl SpaceAction {
    pub(super) const fn spec(self) -> CommandSpec {
        match self {
            Self::Select(_) => SELECT,
            Self::Move { .. } => spec("spaces.move", ObserveOnly),
        }
    }
}

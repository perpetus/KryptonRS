//! Library actions.

use super::{
    CommandSpec,
    HookPolicy::{Interceptable, ObserveOnly},
    spec,
};
use crate::model::library::LibrarySection;

/// Panel commands, separate from mutations to native Library records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryAction {
    Toggle,
    Select(LibrarySection),
    Dismiss,
}

pub const TOGGLE: CommandSpec = spec("library.toggle", Interceptable);

impl LibraryAction {
    pub(super) const fn spec(self) -> CommandSpec {
        match self {
            Self::Toggle => TOGGLE,
            Self::Select(_) => spec("library.select", ObserveOnly),
            Self::Dismiss => spec("library.dismiss", ObserveOnly),
        }
    }
}

//! Navigation actions. Raw location input stays with Krypton.

use super::{
    CommandSpec,
    HookPolicy::{Interceptable, ObserveOnly, Sealed},
    spec,
};
use crate::model::navigation::{Disposition, NavCommand};

/// A browser navigation request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationAction<'a> {
    Step(NavCommand),
    Open {
        text: &'a str,
        disposition: Disposition,
    },
}

pub const BACK: CommandSpec = spec("navigation.back", Interceptable);
pub const FORWARD: CommandSpec = spec("navigation.forward", Interceptable);
pub const RELOAD: CommandSpec = spec("navigation.reload", Interceptable);

impl NavigationAction<'_> {
    pub(super) const fn spec(self) -> CommandSpec {
        match self {
            Self::Open { .. } => spec("navigation.open", Sealed),
            Self::Step(step) => match step {
                NavCommand::Back => BACK,
                NavCommand::Forward => FORWARD,
                NavCommand::Reload => RELOAD,
                NavCommand::Stop => spec("navigation.stop", ObserveOnly),
                NavCommand::Home => spec("navigation.home", ObserveOnly),
            },
        }
    }
}

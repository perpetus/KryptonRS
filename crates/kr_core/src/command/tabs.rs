//! Tab actions.

use super::{
    CommandSpec,
    HookPolicy::{Interceptable, ObserveOnly},
    spec,
};
use crate::{
    core::{
        flags::Flags,
        ids::{SpaceId, TabId},
    },
    model::tabs::TabFlag,
};

/// Tab actions from the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    New,
    Activate(TabId),
    Close(TabId),
    Sleep(TabId),
    ResetPinned(TabId),
    Move {
        tab: TabId,
        space: Option<SpaceId>,
        index: usize,
    },
    Flags {
        tab: TabId,
        mask: Flags<TabFlag>,
        values: Flags<TabFlag>,
    },
}

pub const NEW: CommandSpec = spec("tabs.new", Interceptable);
pub const ACTIVATE: CommandSpec = spec("tabs.activate", Interceptable);
pub const CLOSE: CommandSpec = spec("tabs.close", Interceptable);
pub const SLEEP: CommandSpec = spec("tabs.sleep", Interceptable);

impl TabAction {
    pub(super) const fn spec(self) -> CommandSpec {
        match self {
            Self::New => NEW,
            Self::Activate(_) => ACTIVATE,
            Self::Close(_) => CLOSE,
            Self::Sleep(_) => SLEEP,
            Self::ResetPinned(_) => spec("tabs.reset_pinned", ObserveOnly),
            Self::Move { .. } => spec("tabs.move", ObserveOnly),
            Self::Flags { .. } => spec("tabs.set_flags", ObserveOnly),
        }
    }
}

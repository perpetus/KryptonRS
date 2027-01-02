//! Menu actions.

use super::{
    CommandSpec,
    HookPolicy::{ObserveOnly, Sealed},
    spec,
};
use crate::model::menu::MenuKind;

/// Opening a supported menu can be observed. Native menu row dispatch is sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Open(MenuKind),
    Invoke,
    Dismiss,
}

impl MenuAction {
    pub(super) const fn spec(self) -> CommandSpec {
        match self {
            Self::Open(MenuKind::App) => spec("menu.app", ObserveOnly),
            Self::Open(MenuKind::Tab) => spec("menu.tab", ObserveOnly),
            Self::Open(MenuKind::Space) => spec("menu.space", ObserveOnly),
            Self::Open(_) => spec("menu.open_native", Sealed),
            Self::Invoke => spec("menu.invoke", Sealed),
            Self::Dismiss => spec("menu.dismiss", Sealed),
        }
    }
}

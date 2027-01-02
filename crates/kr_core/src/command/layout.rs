//! Layout actions.

use super::{CommandSpec, HookPolicy::ObserveOnly, spec};
use crate::model::layout::{LayoutPrefs, SidebarToggle};

/// User-directed changes to shell geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayoutAction {
    ResizeSidebar(f32),
    ToggleSidebar(SidebarToggle),
    SetPreferences(LayoutPrefs),
    CommitSettings(LayoutPrefs),
}

impl LayoutAction {
    pub(super) const fn spec(self) -> CommandSpec {
        let name = match self {
            Self::ResizeSidebar(_) => "layout.resize_sidebar",
            Self::ToggleSidebar(_) => "layout.toggle_sidebar",
            Self::SetPreferences(_) | Self::CommitSettings(_) => "layout.set_preferences",
        };
        spec(name, ObserveOnly)
    }
}

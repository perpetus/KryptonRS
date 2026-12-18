use crate::core::ids::{ProfileId, SpaceId, TabId};
use crate::model::{
    space::{ProfileChoice, Space, SpaceProfileStatus},
    space_creation::{PendingSpaceDraft, SpaceCreationState, SpaceCreationVm},
};

/// Operation submitted by the workspace editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WorkspaceEditKind {
    Upsert,
    Remove,
}

/// The draft and permissions captured when the workspace editor opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceEditorState {
    pub open: bool,
    pub can_remove: bool,
    pub serial: u32,
    pub value: Space,
    pub icon_tab: Option<TabId>,
    pub sidebar_creation: Option<SpaceCreationState>,
    pub pending_space_draft: Option<PendingSpaceDraft>,
}

/// Borrowed workspace details. Container state can be read by the presenter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceEditorVm<'a> {
    pub open: bool,
    pub can_remove: bool,
    pub serial: u32,
    pub id: Option<SpaceId>,
    pub name: &'a str,
    pub glyph: &'a str,
    pub icon_tab: Option<TabId>,
    pub profiles: &'a [ProfileChoice],
    pub profile: Option<ProfileId>,
    pub profile_status: SpaceProfileStatus,
    pub profile_locked: bool,
    pub sidebar_creation: Option<SpaceCreationVm>,
}

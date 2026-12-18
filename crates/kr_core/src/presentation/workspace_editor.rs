//! Profile, container and sidebar creation data for the workspace editor.

use crate::model::{
    space_creation::SpaceCreationVm,
    workspace_editor::{WorkspaceEditorState, WorkspaceEditorVm},
};
use crate::state::{containers::ContainerState, workspaces::WorkspacesState};

/// Editor data and the container controls shown when changing a workspace.
#[derive(Debug)]
pub struct WorkspaceEditor<'a> {
    pub details: WorkspaceEditorVm<'a>,
    pub containers: Option<&'a ContainerState>,
}

/// Only workspace edits expose profile assignments and container controls.
#[must_use]
pub fn present_workspace_editor<'a>(
    editor: &'a WorkspaceEditorState,
    workspaces: &'a WorkspacesState,
    containers: Option<&'a ContainerState>,
) -> WorkspaceEditor<'a> {
    let mut details = WorkspaceEditorVm {
        open: editor.open,
        can_remove: editor.can_remove,
        serial: editor.serial,
        id: editor.value.id,
        name: &editor.value.name,
        glyph: &editor.value.glyph,
        icon_tab: editor.icon_tab,
        sidebar_creation: editor.sidebar_creation.map(|creation| SpaceCreationVm {
            interaction: creation.interaction,
            accent: editor.value.color,
        }),
        ..WorkspaceEditorVm::default()
    };
    let containers = if editor.icon_tab.is_none() {
        details.profiles = workspaces.profile_choices();
        if let Some(profile) = editor.value.id.and_then(|id| workspaces.find_profile(id)) {
            details.profile = profile.profile;
            details.profile_status = profile.status;
            details.profile_locked = profile.in_use;
        }
        containers
    } else {
        None
    };
    WorkspaceEditor {
        details,
        containers,
    }
}

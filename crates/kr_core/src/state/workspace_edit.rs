use crate::core::{
    color::Color,
    result::{Error, ErrorCode, Result},
};
use crate::model::{space::Space, workspace_editor::WorkspaceEditKind};

/// Validates a draft for submission. A successful result is still browser-owned.
pub fn prepare_workspace_edit(
    kind: WorkspaceEditKind,
    existing: Option<&Space>,
    can_remove: bool,
    name: &str,
    glyph: &str,
    accent: Color,
) -> Result<Space> {
    if kind == WorkspaceEditKind::Remove {
        return existing
            .filter(|_| can_remove)
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::InvalidArgument, "Workspace cannot be removed"));
    }
    let name = name.trim_matches([' ', '\t', '\r', '\n']);
    if name.is_empty() || name.contains('\0') || glyph.contains('\0') {
        return Err(Error::new(
            ErrorCode::InvalidArgument,
            "Workspace name is required",
        ));
    }
    Ok(Space {
        id: existing.and_then(|value| value.id),
        name: name.to_owned(),
        glyph: glyph.to_owned(),
        color: existing.map_or(accent, |value| value.color),
    })
}

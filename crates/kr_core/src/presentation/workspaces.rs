//! Borrowed workspace rows in browser order.

use crate::core::{color::Color, ids::SpaceId};
use crate::metrics::theme;
use crate::state::workspaces::WorkspacesState;

/// A workspace row. High contrast leaves icon colors to the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceRow<'a> {
    pub id: Option<SpaceId>,
    pub name: &'a str,
    pub glyph: &'a str,
    pub color: Color,
    pub icon_color: Option<Color>,
    pub active: bool,
}

/// Borrow names and glyphs from the current workspace snapshot.
pub fn workspace_rows(
    workspaces: &WorkspacesState,
    dark: bool,
    high_contrast: bool,
) -> impl ExactSizeIterator<Item = WorkspaceRow<'_>> {
    let active = workspaces.active();
    let icon_color = (!high_contrast).then_some(if dark {
        theme::DARK_WORKSPACE_ICON
    } else {
        theme::LIGHT_WORKSPACE_ICON
    });
    workspaces.spaces().iter().map(move |space| WorkspaceRow {
        id: space.id,
        name: &space.name,
        glyph: &space.glyph,
        color: space.color,
        icon_color,
        active: space.id == active,
    })
}

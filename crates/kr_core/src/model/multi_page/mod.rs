//! Models and synchronous rules for more than one visible page.

pub mod glance;
pub mod page_drag;
pub mod split;
pub mod split_layout;
mod split_tree;

/// An invalid multi-page request leaves the current state intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiPageError {
    InvalidGroup,
    InvalidTab,
    DuplicateTab,
    WrongWorkspace,
    Full,
    StaleRevision,
    InvalidGeometry,
    InvalidTransition,
}

pub(super) fn finite_rect(rect: crate::core::geometry::Rect) -> bool {
    [
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        rect.right(),
        rect.bottom(),
    ]
    .into_iter()
    .all(f32::is_finite)
        && rect.width >= 0.0
        && rect.height >= 0.0
}

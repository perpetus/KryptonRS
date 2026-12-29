//! A tab dragged from the tab list over the page it could share a split with.

use crate::core::{geometry::Point, ids::TabId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPageDragPhase {
    /// The pointer is over the page. The answer says whether the tab can join it.
    Move,
    /// The tab was let go there. The answer says whether it joins.
    Drop,
    /// The pointer left again, or the drag ended elsewhere.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabPageDrag {
    pub tab: TabId,
    pub phase: TabPageDragPhase,
    /// The pointer in the browser window.
    pub point: Point,
}

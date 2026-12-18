//! Vertical sidebar: workspace header, Essentials grid, virtualized tab &
//! folder list with drag/drop, workspace swipe, footer strip, and splitter.

pub(crate) mod chrome;
pub(crate) mod favorites_grid;
pub(crate) mod splitter;
pub(crate) mod tab_drag;
pub(crate) mod tab_row;
pub(crate) mod workspace_swipe;

pub(crate) use chrome::SidebarChrome;
pub(crate) use splitter::SidebarSplitter;

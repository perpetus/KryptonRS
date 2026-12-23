//! Vertical sidebar: workspace header, Essentials grid, virtualized tab &
//! folder list with drag/drop, workspace swipe, footer strip, and splitter.

pub(crate) mod chrome;
mod clear_tabs;
mod drop_publication;
pub(crate) mod favorites_grid;
pub(crate) mod pinned_reset;
mod row_exit;
pub(crate) mod row_keys;
mod row_motion;
mod space_strip;
pub(crate) mod splitter;
mod swipe_add;
mod tab_audio;
pub(crate) mod tab_drag;
pub(crate) mod tab_row;
mod transfer_motion;
pub(crate) mod workspace_swipe;

pub(crate) use chrome::SidebarChrome;
pub(crate) use splitter::SidebarSplitter;

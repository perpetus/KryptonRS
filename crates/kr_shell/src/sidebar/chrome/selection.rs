//! Keeping the selected tab's row in view.

use kr_core::core::ids::{SpaceId, TabId};

use super::SidebarChrome;
use crate::{
    ShellSession,
    sidebar::{row_keys::presented_tab, tab_drag::DragSlotKey},
};

/// The selection the list last showed, and the Space it was in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ShownSelection {
    space: Option<SpaceId>,
    tab: Option<TabId>,
}

impl SidebarChrome {
    /// Scrolls a newly selected tab's row into view, such as a new tab at the
    /// top of a list that is scrolled down. A Space switch keeps its place.
    pub(super) fn show_new_selection(&mut self, session: &ShellSession) {
        let store = session.store();
        let shown = ShownSelection {
            space: store.workspaces().active(),
            tab: presented_tab(session),
        };
        let last = std::mem::replace(&mut self.shown_selection, shown);
        if last.space == shown.space
            && last.tab != shown.tab
            && !self.drag.is_active()
            && let Some(tab) = shown.tab
        {
            self.show_row(DragSlotKey::Tab(tab));
        }
    }
}

use std::collections::{HashMap, HashSet};

use crate::core::{
    color::Color,
    ids::{FolderId, SpaceId, TabId},
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    boost::BoostEditorState,
    tabs::{Tab, TabFlag},
    workspace_editor::WorkspaceEditorState,
};
use crate::state::{
    folder_state::FolderState,
    loading_state::NavigationState,
    multi_page_state::{MultiPageChange, MultiPageState},
    tab_previews::TabPreviewState,
};

/// Browser-ordered tabs and their active tab. Indexed reads do not scan the tab strip.
#[derive(Debug, Default)]
pub struct TabsState {
    tabs: Vec<Tab>,
    index: HashMap<TabId, usize>,
    active: Option<TabId>,
}

/// What an update of a tab means for the views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabUpdate {
    /// The record says what it said before.
    Same,
    /// The tab shows something else in its old place.
    Details,
    /// The tab belongs somewhere else in the list.
    Place,
}

/// Changes that other tab-related features handle after the browser removes a tab.
#[derive(Debug)]
pub struct RemovedTab {
    pub tab: Tab,
    pub was_active: bool,
}

/// Feature states that respond when the browser closes a tab.
pub struct TabRemovalContext<'a> {
    pub tabs: &'a mut TabsState,
    pub navigation: &'a mut NavigationState,
    pub multi_page: &'a mut MultiPageState,
    pub preview: &'a mut TabPreviewState,
    pub workspace_editor: &'a mut WorkspaceEditorState,
    pub boost_editor: &'a mut BoostEditorState,
}

/// Outputs the view can refresh after a browser tab removal.
#[derive(Debug)]
pub struct TabRemoval {
    pub removed: RemovedTab,
    pub multi_page: MultiPageChange,
    pub tab_preview: bool,
    pub workspace_editor: bool,
    pub boost_editor: bool,
    pub layout: bool,
}

impl TabRemovalContext<'_> {
    /// Applies a browser close across the participating features.
    pub fn remove(self, id: TabId) -> Result<TabRemoval> {
        if self.tabs.index_of(id).is_none() {
            return Err(unknown_tab(id));
        }
        let workspace_editor =
            self.workspace_editor.open && self.workspace_editor.icon_tab == Some(id);
        let layout = self.workspace_editor.forget_tab(id);
        let boost_editor = self.boost_editor.open && self.boost_editor.draft.tab == Some(id);
        self.boost_editor.forget_tab(id);
        let multi_page = self.multi_page.forget_tab(self.tabs, id);
        let removed = self.tabs.remove(id)?;
        let tab_preview = self.preview.forget_tab(id);
        if removed.was_active {
            self.navigation.reset_active(None);
        }
        Ok(TabRemoval {
            removed,
            multi_page,
            tab_preview,
            workspace_editor,
            boost_editor,
            layout,
        })
    }
}

impl TabsState {
    /// Tabs in the order supplied by the browser.
    #[must_use]
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Active tab reported by the browser.
    #[must_use]
    pub const fn active(&self) -> Option<TabId> {
        self.active
    }

    /// Finds the tab's current position in the browser order.
    #[must_use]
    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// Finds a browser tab.
    #[must_use]
    pub fn find(&self, id: TabId) -> Option<&Tab> {
        self.index_of(id)
            .and_then(|position| self.tabs.get(position))
    }

    /// Inserts a tab at the browser's exact index.
    pub fn insert(&mut self, index: usize, mut tab: Tab, folders: &FolderState) -> Result {
        if self.index.contains_key(&tab.id) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                format!("tab {} already present", tab.id),
            ));
        }
        if index > self.tabs.len() {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                format!("insert index {index} past end ({})", self.tabs.len()),
            ));
        }
        validate_folder(&mut tab, folders);
        self.tabs.insert(index, tab);
        self.reindex_from(index);
        Ok(())
    }

    /// Updates the record while retaining independently published page colour.
    #[expect(
        clippy::indexing_slicing,
        reason = "The index is resolved against the same collection before access or rotation"
    )]
    pub fn update(&mut self, mut tab: Tab, folders: &FolderState) -> Result<TabUpdate> {
        let index = self.index_of(tab.id).ok_or_else(|| unknown_tab(tab.id))?;
        validate_folder(&mut tab, folders);
        tab.page_color = self.tabs[index].page_color;
        let update = if self.tabs[index] == tab {
            TabUpdate::Same
        } else if place(&self.tabs[index]) == place(&tab) {
            TabUpdate::Details
        } else {
            TabUpdate::Place
        };
        self.tabs[index] = tab;
        Ok(update)
    }

    /// Rotates the affected range to match browser ordering.
    #[expect(
        clippy::indexing_slicing,
        reason = "The index is resolved against the same collection before access or rotation"
    )]
    pub fn move_tab(&mut self, id: TabId, to_index: usize) -> Result<bool> {
        let from = self.index_of(id).ok_or_else(|| unknown_tab(id))?;
        if to_index >= self.tabs.len() {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                format!("move index {to_index} past end ({})", self.tabs.len()),
            ));
        }
        if from == to_index {
            return Ok(false);
        }
        if from < to_index {
            self.tabs[from..=to_index].rotate_left(1);
        } else {
            self.tabs[to_index..=from].rotate_right(1);
        }
        self.reindex_from(from.min(to_index));
        Ok(true)
    }

    /// Removes a browser tab. The browser chooses the next active tab.
    ///
    /// Multi-page state must process a removal before this step, while the remaining panes are still indexed.
    pub fn remove(&mut self, id: TabId) -> Result<RemovedTab> {
        let index = self.index.remove(&id).ok_or_else(|| unknown_tab(id))?;
        let tab = self.tabs.remove(index);
        self.reindex_from(index);
        let was_active = self.active == Some(id);
        if was_active {
            self.active = None;
        }
        Ok(RemovedTab { tab, was_active })
    }

    /// Sets or clears the active tab. True indicates a change to page ownership.
    pub fn set_active(&mut self, id: Option<TabId>) -> Result<bool> {
        if let Some(id) = id
            && !self.index.contains_key(&id)
        {
            return Err(unknown_tab(id));
        }
        let changed = self.active != id;
        self.active = id;
        Ok(changed)
    }

    /// Updates page colour and reports whether the visible page changed.
    #[expect(
        clippy::indexing_slicing,
        reason = "The index is resolved against the same collection before access or rotation"
    )]
    pub fn set_page_color(&mut self, id: TabId, color: Color) -> Result<bool> {
        let index = self
            .index_of(id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown tab"))?;
        if color.0 != 0 && color.a() != u8::MAX {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Page color must be opaque",
            ));
        }
        let changed = self.tabs[index].page_color != color;
        self.tabs[index].page_color = color;
        Ok(changed && self.active == Some(id))
    }

    pub(super) fn clear_folders(&mut self, removed: &HashSet<FolderId>) {
        for tab in &mut self.tabs {
            if tab.folder.is_some_and(|id| removed.contains(&id)) {
                tab.folder = None;
            }
        }
    }

    pub(super) fn reconcile_folders(&mut self, folders: &FolderState) {
        for tab in &mut self.tabs {
            validate_folder(tab, folders);
        }
    }

    fn reindex_from(&mut self, index: usize) {
        for (position, tab) in self.tabs.iter().enumerate().skip(index) {
            self.index.insert(tab.id, position);
        }
    }
}

/// What sorts a tab into the sections of the list.
fn place(tab: &Tab) -> (Option<SpaceId>, Option<FolderId>, bool, bool) {
    (
        tab.space,
        tab.folder,
        tab.flags.has(TabFlag::Favorite),
        tab.flags.has(TabFlag::Pinned),
    )
}

fn unknown_tab(id: TabId) -> Error {
    Error::new(ErrorCode::NotFound, format!("no tab {id}"))
}

fn validate_folder(tab: &mut Tab, folders: &FolderState) {
    if let Some(id) = tab.folder
        && (tab.flags.has(TabFlag::Favorite)
            || folders
                .find(id)
                .is_none_or(|folder| folder.space != tab.space))
    {
        tab.folder = None;
    }
}

//! Resolves drop targets into browser intents. Browser publications own the data.

mod split;

use std::num::NonZeroU32;

use crate::{
    core::{
        flags::Flags,
        ids::{FolderId, SpaceId, TabId},
    },
    model::{
        folder::{FolderCommand, FolderCommandKind},
        layout::LayoutFlag,
        library::LibrarySection,
        navigation::Disposition,
        tab_drop::{TabDropSection, TabFlagChange, tab_drop_flags, tab_drop_index},
        tabs::{Tab, TabFlag},
        url_drop::is_dropped_web_url,
        workspace_swipe::{WorkspaceSwipeDirection, WorkspaceSwipeInput},
    },
    state::store::{Changes, Dirty, Store},
};

pub use split::{SplitDropCommand, SplitSide};

/// A drop between tab rows. Neighbours exclude the dragged tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabDrop {
    pub tab: TabId,
    pub previous: Option<TabId>,
    pub next: Option<TabId>,
    pub section: TabDropSection,
    /// The workspace represented by a Library tab strip, if any.
    pub displayed_space: Option<SpaceId>,
}

/// First stage of a tab drop. Send the folder intent before any flag intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabDropPlan {
    pub tab: TabId,
    pub folder: Option<FolderCommand<'static>>,
    pub flags: TabFlagChange,
    space: Option<SpaceId>,
    index: Option<usize>,
}

/// Tab move after the browser has had a chance to publish earlier changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabMove {
    pub tab: TabId,
    pub space: Option<SpaceId>,
    pub index: usize,
}

/// A Library cross-Space drop selects the host callback by active-tab ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTabMove {
    Active(TabMove),
    Background {
        tab: TabId,
        space: SpaceId,
        index: usize,
    },
}

/// A space card reorder uses a Library-local index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibrarySpaceMove {
    pub space: SpaceId,
    pub index: usize,
}

/// A validated external URL drop and effects to deliver before navigating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UrlDrop<'a> {
    pub url: &'a str,
    pub disposition: Disposition,
    pub changes: Changes,
    pub closed_menu: Option<NonZeroU32>,
}

/// A workspace gesture's input consumption and optional switch intent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkspaceSwipe {
    pub consume: bool,
    pub switch_to: Option<SpaceId>,
    pub changes: Changes,
    pub add_progress: Option<f32>,
    pub create: bool,
}

impl Store {
    /// Plans a tab reorder, section change or folder change. Always request a
    /// tab repaint because the drag preview may differ from the host order.
    #[must_use]
    pub fn plan_tab_drop(
        &self,
        drop: TabDrop,
        can_folders: bool,
    ) -> (Changes, Option<TabDropPlan>) {
        (Dirty::Tabs.into(), self.tab_drop_plan(drop, can_folders))
    }

    fn tab_drop_plan(&self, drop: TabDrop, can_folders: bool) -> Option<TabDropPlan> {
        let source = self.tabs.find(drop.tab)?;
        if drop.displayed_space.is_some() && source.space != drop.displayed_space {
            return None;
        }
        let destination = if drop.section == TabDropSection::Essentials {
            None
        } else {
            drop.next
                .or(drop.previous)
                .and_then(|id| self.tabs.find(id))
                .and_then(|tab| tab.folder)
        };
        let section = if destination.is_some() {
            TabDropSection::Pinned
        } else {
            drop.section
        };
        let space = drop
            .displayed_space
            .or_else(|| {
                (section != TabDropSection::Keep || self.is_from_another_space(source))
                    .then(|| self.workspaces.active())
                    .flatten()
            })
            .or(source.space);
        let folder =
            (can_folders && source.folder != destination && section != TabDropSection::Essentials)
                .then_some(FolderCommand {
                    kind: FolderCommandKind::MoveTab,
                    folder: destination,
                    tab: Some(drop.tab),
                    // The reorder path calls BrowserPort directly and uses zero for Space.
                    ..FolderCommand::default()
                });
        Some(TabDropPlan {
            tab: drop.tab,
            folder,
            flags: tab_drop_flags(source.flags, section),
            space,
            index: tab_drop_index(self.tabs.tabs(), drop.tab, drop.previous, drop.next),
        })
    }

    /// Rereads the tab after the preceding folder and flag callbacks return.
    #[must_use]
    pub fn finish_tab_drop(&self, plan: TabDropPlan) -> Option<TabMove> {
        let current = self.tabs.index_of(plan.tab)?;
        let tab = self.tabs.tabs().get(current)?;
        let changes_space = plan.space == self.workspaces.active()
            && !plan.flags.values.has(TabFlag::Favorite)
            && self.is_from_another_space(tab);
        // An empty Space has no neighbour that gives the tab a place.
        let index = plan.index.or_else(|| changes_space.then_some(current))?;
        if (plan.flags.values.has(TabFlag::Favorite) && !tab.flags.has(TabFlag::Favorite))
            || (current == index && !changes_space)
        {
            return None;
        }
        Some(TabMove {
            tab: plan.tab,
            space: plan.space,
            index,
        })
    }

    /// Whether a drop in the shown Space brings `tab` over from another one.
    #[must_use]
    pub fn drop_changes_space(&self, tab: TabId) -> bool {
        self.tabs
            .find(tab)
            .is_some_and(|tab| self.is_from_another_space(tab))
    }

    /// Essentials are in every Space.
    fn is_from_another_space(&self, tab: &Tab) -> bool {
        self.workspaces.active().is_some()
            && tab.space.is_some()
            && tab.space != self.workspaces.active()
            && !tab.flags.has(TabFlag::Favorite)
    }

    /// Forms a tab-into-folder drop. A split pane must detach successfully
    /// first. `child_index` places the tab among the folder's subfolders and
    /// own tabs (`crate::model::folder_order`); `None` keeps the browser's
    /// placement.
    #[must_use]
    pub fn tab_folder_drop(
        &self,
        tab: TabId,
        folder: FolderId,
        child_index: Option<usize>,
    ) -> Option<(Changes, FolderCommand<'static>)> {
        self.folder_drop(FolderCommand {
            kind: FolderCommandKind::MoveTab,
            folder: Some(folder),
            tab: Some(tab),
            child_index,
            ..FolderCommand::default()
        })
    }

    /// Forms a folder reorder or reparenting request. The browser validates
    /// the tree. Inside a parent folder, `child_index` places the folder
    /// among the parent's subfolders and own tabs.
    #[must_use]
    pub fn folder_reorder_drop(
        &self,
        folder: FolderId,
        parent: Option<FolderId>,
        index: usize,
        child_index: Option<usize>,
    ) -> Option<(Changes, FolderCommand<'static>)> {
        self.folder_drop(FolderCommand {
            kind: FolderCommandKind::Move,
            folder: Some(folder),
            parent,
            index,
            child_index,
            ..FolderCommand::default()
        })
    }

    fn folder_drop(
        &self,
        mut command: FolderCommand<'static>,
    ) -> Option<(Changes, FolderCommand<'static>)> {
        if self.onboarding.open {
            return None;
        }
        command.space = self.workspaces.active();
        Some((Dirty::Tabs.into(), command))
    }

    /// Resolves a Space card reorder in the open Library Spaces view.
    #[must_use]
    pub fn library_space_drop(&self, space: SpaceId, index: usize) -> Option<LibrarySpaceMove> {
        self.shows_library_spaces()
            .then(|| self.space_drop(space, index))
            .flatten()
    }

    /// Resolves a Space's new place among its neighbours.
    #[must_use]
    pub fn space_drop(&self, space: SpaceId, index: usize) -> Option<LibrarySpaceMove> {
        let spaces = self.workspaces.spaces();
        (!self.onboarding.open
            && index < spaces.len()
            && spaces
                .iter()
                .position(|item| item.id == Some(space))
                .is_some_and(|current| current != index))
        .then_some(LibrarySpaceMove { space, index })
    }

    /// Resolves a cross-Space tab drop without moving a tab across profiles.
    #[must_use]
    pub fn library_tab_drop(
        &self,
        id: TabId,
        space: SpaceId,
        index: usize,
    ) -> Option<LibraryTabMove> {
        let tab = self.tabs.find(id)?;
        let excluded = Flags::from(TabFlag::Favorite) | TabFlag::Pinned.into();
        if !self.shows_library_spaces()
            || self.workspaces.find(space).is_none()
            || tab.space == Some(space)
            || tab.folder.is_some()
            || self.multi_page.split_for_tab(id).is_some()
            || self.multi_page.is_transient_tab(id)
            || tab.flags.has_any(excluded)
        {
            return None;
        }
        let source_profile = self.container_profile(tab.space)?;
        if self.container_profile(Some(space)) != Some(source_profile) {
            return None;
        }
        if self.tabs.active() != Some(id) {
            return Some(LibraryTabMove::Background {
                tab: id,
                space,
                index,
            });
        }
        let mut last_peer = None;
        let mut local = 0;
        let mut global = 0;
        for tab in self.tabs.tabs().iter().filter(|tab| tab.id != id) {
            let peer = tab.space == Some(space) && !tab.flags.has(TabFlag::Favorite);
            if peer {
                if local == index {
                    return Some(LibraryTabMove::Active(TabMove {
                        tab: id,
                        space: Some(space),
                        index: global,
                    }));
                }
                local += 1;
                last_peer = Some(global + 1);
            }
            global += 1;
        }
        Some(LibraryTabMove::Active(TabMove {
            tab: id,
            space: Some(space),
            index: last_peer.unwrap_or(global),
        }))
    }

    fn shows_library_spaces(&self) -> bool {
        self.library.open && self.library.section == LibrarySection::Spaces
    }

    /// Routes a dropped web URL through the browser's new-tab navigation.
    #[must_use]
    pub fn url_drop<'a>(&mut self, url: &'a str) -> Option<UrlDrop<'a>> {
        is_dropped_web_url(url).then(|| UrlDrop {
            url,
            disposition: Disposition::NewTab,
            changes: self
                .close_editors(super::appearance_editors::AppearanceDismissalSource::UrlDrag)
                | self.close_address(),
            closed_menu: self.menus.retire(),
        })
    }

    /// Tracks a workspace swipe and returns at most one switch per gesture.
    /// The active workspace changes when the browser publishes its selection.
    #[must_use]
    pub fn workspace_swipe(
        &mut self,
        input: WorkspaceSwipeInput,
        can_switch: bool,
        add_width: Option<f32>,
    ) -> WorkspaceSwipe {
        let spaces = self.workspaces.spaces();
        if !can_switch
            || !self.window.prefs().flags.has(LayoutFlag::WorkspaceSwipe)
            || spaces.is_empty()
            || self.onboarding.open
            || self.settings.open
            || self.command_bar.open
            || self.themes.editor().is_some()
            || self.workspace_editor.open
            || self.workspace_editor.pending_space_draft.is_some()
            || self.boost.open
            || self.multi_page.chooser().is_some()
            || self.menu().is_some()
            || self.library.open
        {
            self.window.workspace_swipe.reset();
            return WorkspaceSwipe::default();
        }
        let at_last = spaces.last().and_then(|space| space.id) == self.workspaces.active();
        let edge_width = add_width.filter(|width| at_last && width.is_finite() && *width > 0.0);
        let update = self.window.workspace_swipe.update(input, edge_width);
        let switch_to = update.direction.and_then(|direction| {
            if spaces.len() < 2 {
                return None;
            }
            let index = spaces
                .iter()
                .position(|item| item.id == self.workspaces.active())?;
            let offset = match direction {
                WorkspaceSwipeDirection::Next => 1,
                WorkspaceSwipeDirection::Previous => spaces.len() - 1,
            };
            spaces.get((index + offset) % spaces.len())?.id
        });
        WorkspaceSwipe {
            consume: update.consume,
            add_progress: update.add_progress,
            create: update.create,
            switch_to,
            changes: if switch_to.is_some() {
                self.dismiss_preview()
            } else {
                Changes::EMPTY
            },
        }
    }
}

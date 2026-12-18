//! Flatten the active workspace's folder hierarchy for the sidebar.

use crate::core::ids::{FolderId, SpaceId, TabId};
use crate::metrics::{folder, tabs};
use crate::model::folder::{Folder, MAX_FOLDER_DEPTH};
use crate::model::folder_order::sibling_key;
use crate::presentation::tabs::TabRow;
use crate::state::folder_state::FolderState;

/// Root rows use the standard tab inset. Each nesting level adds a visible step.
#[must_use]
pub const fn folder_row_inset(depth: usize) -> f32 {
    tabs::PADDING + folder::INDENT * depth as f32
}

/// The mutually exclusive kinds of item in a flattened folder tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRowKind {
    Folder(FolderId),
    Tab(TabId),
}

/// A visible tree row. Collapsed ancestors can still contain the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderRow {
    pub kind: FolderRowKind,
    pub depth: usize,
    pub contains_active: bool,
}

/// Display data for a folder, borrowed from its owning state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderItem<'a> {
    pub id: FolderId,
    pub parent: Option<FolderId>,
    pub name: &'a str,
    pub glyph: &'a str,
    pub order: usize,
    pub collapsed: bool,
}

/// Present the metadata used by the tab surface. Editor capabilities come from settings.
#[must_use]
pub fn present_folder_item(folder: &Folder) -> FolderItem<'_> {
    FolderItem {
        id: folder.id,
        parent: folder.parent,
        name: &folder.name,
        glyph: &folder.glyph,
        order: folder.order,
        collapsed: folder.collapsed,
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct FolderLinks {
    child: Option<usize>,
    sibling: Option<usize>,
    tab: Option<usize>,
    last_tab: Option<usize>,
    active: bool,
}

/// Reusable links and output buffers for flattening folder rows.
#[derive(Debug, Default)]
pub struct FolderRows {
    rows: Vec<FolderRow>,
    links: Vec<FolderLinks>,
    order: Vec<usize>,
    next_tab: Vec<Option<usize>>,
}

impl FolderRows {
    /// Current visible hierarchy in display order.
    #[must_use]
    pub fn rows(&self) -> &[FolderRow] {
        &self.rows
    }

    /// Borrow metadata for the workspace's folders in display order.
    pub fn items<'a>(&'a self, state: &'a FolderState) -> impl Iterator<Item = FolderItem<'a>> {
        self.order
            .iter()
            .filter_map(|&index| state.folders().get(index))
            .map(present_folder_item)
    }

    /// Rebuild visible rows and report changes to row identity, order or depth.
    /// Activity flags update on every call, including when the structure stays the same.
    #[expect(
        clippy::indexing_slicing,
        reason = "The tree walk uses indices from the folder and tab snapshots that built these links"
    )]
    pub fn update(&mut self, state: &FolderState, space: Option<SpaceId>, tabs: &[TabRow]) -> bool {
        let folders = state.folders();
        self.links.clear();
        self.links.resize(folders.len(), FolderLinks::default());
        self.order.clear();
        self.order.extend(
            folders
                .iter()
                .enumerate()
                .filter_map(|(index, folder)| (folder.space == space).then_some(index)),
        );
        self.order
            .sort_unstable_by_key(|&index| sibling_key(&folders[index]));

        let mut root = None;
        // Prepend in reverse order so siblings stay ordered without per-folder lists.
        for &index in self.order.iter().rev() {
            let parent = folders[index].parent.and_then(|id| state.index_of(id));
            self.links[index].sibling = parent.map_or(root, |parent| self.links[parent].child);
            if let Some(parent) = parent {
                self.links[parent].child = Some(index);
            } else {
                root = Some(index);
            }
        }

        self.next_tab.clear();
        self.next_tab.resize(tabs.len(), None);
        for (index, tab) in tabs.iter().enumerate() {
            let Some(folder) = tab.folder.and_then(|id| state.index_of(id)) else {
                continue;
            };
            let link = &mut self.links[folder];
            if let Some(previous) = link.last_tab {
                self.next_tab[previous] = Some(index);
            } else {
                link.tab = Some(index);
            }
            link.last_tab = Some(index);
            if tab.active {
                let mut ancestor = Some(folder);
                for _ in 0..MAX_FOLDER_DEPTH {
                    let Some(index) = ancestor else { break };
                    self.links[index].active = true;
                    ancestor = folders[index].parent.and_then(|id| state.index_of(id));
                }
            }
        }

        let mut count = 0;
        let mut changed = false;
        let mut emit = |row: FolderRow| {
            if let Some(previous) = self.rows.get_mut(count) {
                changed |= previous.kind != row.kind || previous.depth != row.depth;
                *previous = row;
            } else {
                self.rows.push(row);
                changed = true;
            }
            count += 1;
        };
        FolderTree {
            folders,
            links: &self.links,
            tabs,
            next_tab: &self.next_tab,
        }
        .append(&mut emit, root, 0, false);
        changed |= count != self.rows.len();
        self.rows.truncate(count);
        changed
    }
}

struct FolderTree<'a> {
    folders: &'a [Folder],
    links: &'a [FolderLinks],
    tabs: &'a [TabRow],
    next_tab: &'a [Option<usize>],
}

impl FolderTree<'_> {
    #[expect(
        clippy::indexing_slicing,
        reason = "The tree walk uses indices from the folder and tab snapshots that built these links"
    )]
    fn append(
        &self,
        emit: &mut impl FnMut(FolderRow),
        mut next: Option<usize>,
        depth: usize,
        active_only: bool,
    ) {
        while let Some(index) = next {
            next = self.links[index].sibling;
            self.append_folder(emit, index, depth, active_only);
        }
    }

    /// Emits a folder, then its subfolders and own tabs merged by slot
    /// (`crate::model::folder_order`). Hidden tabs of a collapsed folder
    /// still count towards the slots.
    #[expect(
        clippy::indexing_slicing,
        reason = "The tree walk uses indices from the folder and tab snapshots that built these links"
    )]
    fn append_folder(
        &self,
        emit: &mut impl FnMut(FolderRow),
        index: usize,
        depth: usize,
        active_only: bool,
    ) {
        let link = &self.links[index];
        if active_only && !link.active {
            return;
        }
        let folder = &self.folders[index];
        emit(FolderRow {
            kind: FolderRowKind::Folder(folder.id),
            depth,
            contains_active: link.active,
        });
        let collapsed = active_only || folder.collapsed;
        let mut child = link.child;
        let mut tab = link.tab;
        let mut own_tabs = 0_usize;
        while let Some(tab_index) = tab {
            while let Some(child_index) = child
                && self.folders[child_index].tab_slot <= own_tabs
            {
                child = self.links[child_index].sibling;
                self.append_folder(emit, child_index, depth + 1, collapsed);
            }
            let row = self.tabs[tab_index];
            if !collapsed || row.active {
                emit(FolderRow {
                    kind: FolderRowKind::Tab(row.id),
                    depth: depth + 1,
                    contains_active: false,
                });
            }
            own_tabs += 1;
            tab = self.next_tab[tab_index];
        }
        self.append(emit, child, depth + 1, collapsed);
    }
}

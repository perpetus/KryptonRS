//! Library workspace cards and browser-order tab and folder rows.

use std::collections::HashMap;

use crate::core::{
    color::Color,
    ids::{FolderId, ImageId, SpaceId, TabId},
};
use crate::metrics::library as tokens;
use crate::model::{folder::MAX_FOLDER_DEPTH, tabs::TabFlag, workspace_theme::WorkspaceTheme};
use crate::state::{
    folder_state::FolderState, multi_page_state::MultiPageState, onboarding_state::OnboardingState,
    tabs::TabsState, theme_editor_state::WorkspaceThemesState, workspaces::WorkspacesState,
};

/// Either a folder or tab row in a workspace card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceRowKind<'a> {
    Folder {
        id: FolderId,
        glyph: &'a str,
    },
    Tab {
        id: TabId,
        image: Option<ImageId>,
        index: usize,
        active: bool,
        movable: bool,
    },
}

/// A visible row borrowing browser-owned labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceRow<'a> {
    pub kind: SpaceRowKind<'a>,
    pub parent: Option<FolderId>,
    pub title: &'a str,
    pub depth: usize,
}

/// One workspace card plus the slice of the shared row buffer it owns.
#[derive(Clone, Copy, Debug)]
pub struct SpaceCard<'a> {
    pub id: Option<SpaceId>,
    pub name: &'a str,
    pub glyph: &'a str,
    pub color: Color,
    pub theme: Option<&'a WorkspaceTheme>,
    pub first: usize,
    pub count: usize,
    pub tab_count: usize,
    pub pinned_row_count: usize,
    pub active: bool,
}

#[derive(Clone, Copy, Debug)]
struct IndexedTab {
    source: usize,
    index: usize,
}

#[derive(Debug, Default)]
struct SpaceRows {
    roots: Vec<usize>,
    pinned: Vec<IndexedTab>,
    free: Vec<IndexedTab>,
    count: usize,
}

#[derive(Debug, Default)]
struct FolderRows {
    tabs: Vec<IndexedTab>,
    children: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
enum RowSource {
    Folder(usize),
    Tab(IndexedTab),
}

#[derive(Clone, Copy, Debug)]
struct RowIndex {
    source: RowSource,
    depth: usize,
}

#[derive(Debug)]
struct CardRange {
    first: usize,
    count: usize,
    tab_count: usize,
    pinned_row_count: usize,
}

/// Reusable indices and row buffers for the Library's Spaces section.
#[derive(Debug, Default)]
pub struct LibrarySpaces {
    by_space: HashMap<Option<SpaceId>, SpaceRows>,
    by_folder: HashMap<FolderId, FolderRows>,
    cards: Vec<CardRange>,
    rows: Vec<RowIndex>,
}

impl LibrarySpaces {
    /// Refresh on open, or workspace, tab or folder changes while Spaces is shown.
    pub fn rebuild(
        &mut self,
        workspaces: &WorkspacesState,
        folders: &FolderState,
        tabs: &TabsState,
        pages: &MultiPageState,
    ) {
        self.by_space
            .retain(|id, _| id.is_some_and(|id| workspaces.find(id).is_some()));
        self.by_folder.retain(|&id, _| folders.find(id).is_some());
        for list in self.by_space.values_mut() {
            list.roots.clear();
            list.pinned.clear();
            list.free.clear();
            list.count = 0;
        }
        for list in self.by_folder.values_mut() {
            list.tabs.clear();
            list.children.clear();
        }
        for (index, folder) in folders.folders().iter().enumerate() {
            if let Some(parent) = folder.parent.filter(|&id| folders.find(id).is_some()) {
                self.by_folder
                    .entry(parent)
                    .or_default()
                    .children
                    .push(index);
            } else {
                self.by_space
                    .entry(folder.space)
                    .or_default()
                    .roots
                    .push(index);
            }
        }
        for (source, tab) in tabs.tabs().iter().enumerate() {
            if tab.flags.has(TabFlag::Favorite) {
                continue;
            }
            let list = self.by_space.entry(tab.space).or_default();
            let index = list.count;
            list.count += 1;
            // Transient pages count towards browser indices but do not get their own row.
            if pages.is_transient_tab(tab.id) {
                continue;
            }
            let tab_index = IndexedTab { source, index };
            if let Some(folder) = tab.folder.filter(|&id| folders.find(id).is_some()) {
                self.by_folder
                    .entry(folder)
                    .or_default()
                    .tabs
                    .push(tab_index);
            } else if tab.flags.has(TabFlag::Pinned) {
                list.pinned.push(tab_index);
            } else {
                list.free.push(tab_index);
            }
        }

        self.cards.clear();
        self.rows.clear();
        for workspace in workspaces.spaces() {
            let first = self.rows.len();
            let mut pinned_row_count = 0;
            let mut tab_count = 0;
            if let Some(list) = self.by_space.get(&workspace.id) {
                tab_count = list.count;
                for &folder in &list.roots {
                    append_folder(&mut self.rows, &self.by_folder, folders, folder, 0);
                }
                append_tabs(&mut self.rows, &list.pinned, 0);
                pinned_row_count = self.rows.len() - first;
                append_tabs(&mut self.rows, &list.free, 0);
            }
            self.cards.push(CardRange {
                first,
                count: self.rows.len() - first,
                tab_count,
                pinned_row_count,
            });
        }
    }

    /// The full width includes the trailing add control even when there are no workspaces.
    #[must_use]
    pub fn width(&self) -> f32 {
        self.cards.len() as f32 * (tokens::SPACE_CARD_WIDTH + tokens::SPACE_CARD_GAP)
            + tokens::SPACE_ADD_SIZE
            + 2.0 * tokens::SPACE_CARD_PADDING
    }

    /// Borrow the card content and the effective workspace theme for each space.
    pub fn cards<'a>(
        &'a self,
        workspaces: &'a WorkspacesState,
        themes: &'a WorkspaceThemesState,
        onboarding: &'a OnboardingState,
    ) -> impl Iterator<Item = SpaceCard<'a>> {
        workspaces
            .spaces()
            .iter()
            .zip(&self.cards)
            .map(move |(space, range)| SpaceCard {
                id: space.id,
                name: &space.name,
                glyph: &space.glyph,
                color: space.color,
                theme: themes.theme_for(space.id, onboarding),
                first: range.first,
                count: range.count,
                tab_count: range.tab_count,
                pinned_row_count: range.pinned_row_count,
                active: space.id == workspaces.active(),
            })
    }

    /// Read a row at its position in the shared card row buffer.
    #[must_use]
    pub fn row_at<'a>(
        &self,
        position: usize,
        folders: &'a FolderState,
        tabs: &'a TabsState,
        pages: &MultiPageState,
    ) -> Option<SpaceRow<'a>> {
        let row = self.rows.get(position)?;
        let depth = row.depth;
        Some(match row.source {
            RowSource::Folder(index) => {
                let folder = folders.folders().get(index)?;
                SpaceRow {
                    kind: SpaceRowKind::Folder {
                        id: folder.id,
                        glyph: &folder.glyph,
                    },
                    parent: folder.parent,
                    title: &folder.name,
                    depth,
                }
            }
            RowSource::Tab(indexed) => {
                let tab = tabs.tabs().get(indexed.source)?;
                SpaceRow {
                    kind: SpaceRowKind::Tab {
                        id: tab.id,
                        image: tab.favicon,
                        index: indexed.index,
                        active: Some(tab.id) == tabs.active(),
                        movable: tab.folder.is_none()
                            && !tab.flags.has(TabFlag::Favorite)
                            && !tab.flags.has(TabFlag::Pinned)
                            && pages.split_for_tab(tab.id).is_none(),
                    },
                    parent: tab.folder,
                    title: if tab.title.is_empty() {
                        &tab.url
                    } else {
                        &tab.title
                    },
                    depth,
                }
            }
        })
    }
}

fn append_tabs(rows: &mut Vec<RowIndex>, tabs: &[IndexedTab], depth: usize) {
    rows.extend(tabs.iter().map(|&tab| RowIndex {
        source: RowSource::Tab(tab),
        depth,
    }));
}

#[expect(
    clippy::indexing_slicing,
    reason = "The folder index comes from this folder state"
)]
fn append_folder(
    rows: &mut Vec<RowIndex>,
    links: &HashMap<FolderId, FolderRows>,
    folders: &FolderState,
    index: usize,
    depth: usize,
) {
    if depth >= MAX_FOLDER_DEPTH {
        return;
    }
    rows.push(RowIndex {
        source: RowSource::Folder(index),
        depth,
    });
    if let Some(list) = links.get(&folders.folders()[index].id) {
        append_tabs(rows, &list.tabs, depth + 1);
        for &child in &list.children {
            append_folder(rows, links, folders, child, depth + 1);
        }
    }
}

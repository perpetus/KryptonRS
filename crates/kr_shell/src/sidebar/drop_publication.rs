//! The drop target is tentative until the browser publishes the requested placement.

use kr_core::{
    core::ids::{FolderId, TabId},
    model::{
        folder_order::{FolderChild, is_own_tab, sibling_key},
        tab_drop::{TabDropSection, tab_drop_flags, tab_drop_index},
        tabs::{Tab, TabFlag},
    },
    state::store::{Store, drag::TabDrop},
};

use super::tab_drag::DragSlotKey;

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Tab {
        request: TabDrop,
        folder: Option<FolderId>,
    },
    FolderTab {
        tab: TabId,
        folder: FolderId,
        child_index: Option<usize>,
    },
    Folder {
        folder: FolderId,
        parent: Option<FolderId>,
        order: usize,
        child_index: Option<usize>,
    },
    /// Beside `target`, in the split row that shows both.
    Split { dragged: TabId, target: TabId },
}

impl Destination {
    pub(super) fn tab(request: TabDrop, store: &Store) -> Self {
        let folder = (request.section != TabDropSection::Essentials)
            .then(|| request.next.or(request.previous))
            .flatten()
            .and_then(|id| store.tabs().find(id))
            .and_then(|tab| tab.folder);
        Self::Tab { request, folder }
    }

    /// The dragged item's own row. A split shows it in another tab's row.
    pub(super) const fn key(self) -> Option<DragSlotKey> {
        match self {
            Self::Tab { request, .. } => Some(DragSlotKey::Tab(request.tab)),
            Self::FolderTab { tab, .. } => Some(DragSlotKey::Tab(tab)),
            Self::Folder { folder, .. } => Some(DragSlotKey::Folder(folder)),
            Self::Split { .. } => None,
        }
    }

    /// The tab whose row the dragged tab joins.
    pub(super) const fn joined(self) -> Option<TabId> {
        match self {
            Self::Split { target, .. } => Some(target),
            Self::Tab { .. } | Self::FolderTab { .. } | Self::Folder { .. } => None,
        }
    }

    pub(super) const fn essential(self) -> Option<TabId> {
        match self {
            Self::Tab { request, .. } if matches!(request.section, TabDropSection::Essentials) => {
                Some(request.tab)
            }
            Self::Tab { .. }
            | Self::FolderTab { .. }
            | Self::Folder { .. }
            | Self::Split { .. } => None,
        }
    }

    pub(super) fn exists(self, store: &Store) -> bool {
        let tab = |id| store.tabs().find(id).is_some();
        match self {
            Self::Tab { request, .. } => tab(request.tab),
            Self::FolderTab { tab: id, .. } => tab(id),
            Self::Folder { folder, .. } => store.folders().find(folder).is_some(),
            Self::Split { dragged, target } => tab(dragged) && tab(target),
        }
    }

    pub(super) fn matches(self, store: &Store) -> bool {
        match self {
            Self::Split { dragged, target } => store
                .multi_page()
                .split_for_tab(target)
                .is_some_and(|group| group.tabs().contains(&dragged)),
            Self::Tab { request, folder } => {
                let Some(index) = store.tabs().index_of(request.tab) else {
                    return false;
                };
                let tabs = store.tabs().tabs();
                let Some(tab) = tabs.get(index) else {
                    return false;
                };
                let section = if folder.is_some() {
                    TabDropSection::Pinned
                } else {
                    request.section
                };
                let before = request
                    .previous
                    .filter(|id| store.tabs().find(*id).is_some());
                let after = request.next.filter(|id| store.tabs().find(*id).is_some());
                let lost_anchors = before != request.previous || after != request.next;
                !lost_anchors
                    && in_shown_space(store, tab)
                    && tab.folder == folder
                    && tab_drop_flags(tab.flags, section).mask.is_empty()
                    && tab_drop_index(tabs, request.tab, before, after)
                        .is_none_or(|target| target == index)
            }
            Self::FolderTab {
                tab,
                folder,
                child_index,
            } => {
                store
                    .tabs()
                    .find(tab)
                    .is_some_and(|tab| is_own_tab(tab, folder) && in_shown_space(store, tab))
                    && child_index.is_none_or(|index| {
                        child_rank(store, folder, FolderChild::Tab(tab)) == Some(index)
                    })
            }
            Self::Folder {
                folder,
                parent,
                order,
                child_index,
            } => {
                let Some(current) = store.folders().find(folder).filter(|current| {
                    current.parent == parent && current.space == store.workspaces().active()
                }) else {
                    return false;
                };
                if let Some((container, index)) = parent.zip(child_index) {
                    child_rank(store, container, FolderChild::Folder(folder)) == Some(index)
                } else {
                    let at = sibling_key(current);
                    let preceding = store
                        .folders()
                        .folders()
                        .iter()
                        .filter(|sibling| {
                            sibling.space == current.space
                                && sibling.parent == parent
                                && sibling_key(sibling) < at
                        })
                        .count();
                    preceding == order
                }
            }
        }
    }
}

/// A drop takes a tab along to the Space the sidebar shows. Essentials are in
/// every Space.
fn in_shown_space(store: &Store, tab: &Tab) -> bool {
    tab.space == store.workspaces().active() || tab.flags.has(TabFlag::Favorite)
}

fn child_rank(store: &Store, parent: FolderId, child: FolderChild) -> Option<usize> {
    let tabs = store
        .tabs()
        .tabs()
        .iter()
        .filter(|tab| is_own_tab(tab, parent));
    let folders = store
        .folders()
        .folders()
        .iter()
        .filter(|folder| folder.parent == Some(parent));
    match child {
        FolderChild::Tab(id) => {
            let tab_slot = tabs.into_iter().position(|tab| tab.id == id)?;
            Some(tab_slot + folders.filter(|folder| folder.tab_slot <= tab_slot).count())
        }
        FolderChild::Folder(id) => {
            let current = store.folders().find(id)?;
            let order = sibling_key(current);
            let own_tabs = tabs.take(current.tab_slot).count();
            Some(own_tabs + folders.filter(|folder| sibling_key(folder) < order).count())
        }
    }
}

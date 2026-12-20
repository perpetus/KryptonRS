//! The drop target is tentative until the browser publishes the requested placement.

use kr_core::{
    core::ids::{FolderId, TabId},
    model::{
        folder_order::{FolderChild, is_own_tab, sibling_key},
        tab_drop::{TabDropSection, tab_drop_flags, tab_drop_index},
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

    pub(super) const fn key(self) -> DragSlotKey {
        match self {
            Self::Tab { request, .. } => DragSlotKey::Tab(request.tab),
            Self::FolderTab { tab, .. } => DragSlotKey::Tab(tab),
            Self::Folder { folder, .. } => DragSlotKey::Folder(folder),
        }
    }

    pub(super) const fn essential(self) -> Option<TabId> {
        match self {
            Self::Tab { request, .. } if matches!(request.section, TabDropSection::Essentials) => {
                Some(request.tab)
            }
            Self::Tab { .. } | Self::FolderTab { .. } | Self::Folder { .. } => None,
        }
    }

    pub(super) fn exists(self, store: &Store) -> bool {
        match self.key() {
            DragSlotKey::Tab(id) => store.tabs().find(id).is_some(),
            DragSlotKey::Folder(id) => store.folders().find(id).is_some(),
            DragSlotKey::PinnedHeader | DragSlotKey::TodayHeader | DragSlotKey::NewTabRow => false,
        }
    }

    pub(super) fn matches(self, store: &Store) -> bool {
        match self {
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
                    .is_some_and(|tab| is_own_tab(tab, folder))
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
                let Some(current) = store
                    .folders()
                    .find(folder)
                    .filter(|current| current.parent == parent)
                else {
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

//! The browser's side of folder order for the preview. It places a moved tab
//! or subfolder at its drop position and keeps subfolders anchored when a
//! folder's own tabs change (`kr_core::model::folder_order`).

use gpui::{App, Entity};
use kr_core::{
    core::{
        ids::{FolderId, TabId},
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::{
        folder::Folder,
        folder_order::{
            FolderChild, is_own_tab, merge_children, reanchor_slot, sibling_key, slots_of,
            subfolders_in_order,
        },
        tabs::TabFlag,
    },
    state::store::Store,
};
use kr_shell::ShellSession;

/// `container`'s own tabs in tab-strip order.
pub(crate) fn own_tabs(store: &Store, container: FolderId) -> Vec<TabId> {
    store
        .tabs()
        .tabs()
        .iter()
        .filter(|tab| is_own_tab(tab, container))
        .map(|tab| tab.id)
        .collect()
}

/// Keeps `container`'s subfolders after the tabs above them once its own
/// tabs have changed from `before`.
pub(crate) fn reanchor(
    session: &Entity<ShellSession>,
    container: FolderId,
    before: &[TabId],
    cx: &mut App,
) -> CoreResult {
    let updates: Vec<Folder> = {
        let store = session.read(cx).store();
        let after = own_tabs(store, container);
        store
            .folders()
            .folders()
            .iter()
            .filter(|folder| folder.parent == Some(container))
            .filter_map(|folder| {
                let tab_slot = reanchor_slot(folder.tab_slot, before, &after);
                (tab_slot != folder.tab_slot).then(|| Folder {
                    tab_slot,
                    ..folder.clone()
                })
            })
            .collect()
    };
    upsert_all(session, updates, cx)
}

/// Moves a tab into `folder`, or out of folders for `None`. With
/// `child_index`, the tab takes that position among the folder's subfolders
/// and own tabs; otherwise it keeps its place in the tab strip.
pub(crate) fn move_tab(
    session: &Entity<ShellSession>,
    tab_id: TabId,
    folder: Option<FolderId>,
    child_index: Option<usize>,
    cx: &mut App,
) -> CoreResult {
    let (mut tab, source_before, destination_before) = {
        let store = session.read(cx).store();
        let tab = store
            .tabs()
            .find(tab_id)
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "unknown tab"))?;
        let source_before = tab.folder.map(|id| (id, own_tabs(store, id)));
        let destination_before = folder.map(|id| own_tabs(store, id));
        (tab, source_before, destination_before)
    };
    let source = tab.folder;
    tab.folder = folder;
    if folder.is_some() {
        tab.flags.set(TabFlag::Favorite, false);
        tab.flags.set(TabFlag::Pinned, true);
    }
    session.update(cx, |s, cx| s.update_tab(tab, cx))?;

    let placed = match (folder, child_index) {
        (Some(destination), Some(index)) => {
            place_tab(session, tab_id, destination, source, index, cx)?;
            Some(destination)
        }
        (Some(destination), None) => {
            if let Some(before) = &destination_before {
                reanchor(session, destination, before, cx)?;
            }
            Some(destination)
        }
        (None, _) => None,
    };
    if let Some((source, before)) = source_before
        && placed != Some(source)
    {
        reanchor(session, source, &before, cx)?;
    }
    Ok(())
}

/// Moves `id` to `parent` at `index` among its sibling folders. Inside a
/// parent folder, `child_index` places it among the parent's subfolders and
/// own tabs; without it, the folder goes above the parent's tabs.
pub(crate) fn move_folder(
    session: &Entity<ShellSession>,
    id: FolderId,
    parent: Option<FolderId>,
    index: usize,
    child_index: Option<usize>,
    cx: &mut App,
) -> CoreResult {
    let updates = {
        let store = session.read(cx).store();
        let folders = store.folders();
        let mut folder = folders
            .find(id)
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "unknown folder"))?;
        folder.parent = parent;
        folder.order = index;
        folder.tab_slot = 0;
        let mut updates = Vec::new();
        if let (Some(parent), Some(child_index)) = (parent, child_index) {
            let tabs = own_tabs(store, parent);
            let mut subfolders = Vec::new();
            subfolders_in_order(folders.folders(), parent, &mut subfolders);
            subfolders.retain(|sibling| sibling.id != id);
            let mut children = Vec::new();
            merge_children(&subfolders, &tabs, &mut children);
            children.insert(child_index.min(children.len()), FolderChild::Folder(id));
            for (order, (child, tab_slot)) in slots_of(&children).enumerate() {
                let mut sibling = if child == id {
                    folder.clone()
                } else {
                    folders
                        .find(child)
                        .cloned()
                        .ok_or_else(|| Error::new(ErrorCode::NotFound, "unknown folder"))?
                };
                sibling.order = order;
                sibling.tab_slot = tab_slot;
                updates.push(sibling);
            }
        } else {
            updates.push(folder);
        }
        updates
    };
    upsert_all(session, updates, cx)
}

/// Puts `tab_id`, already assigned to `destination`, at `index` among the
/// destination's subfolders and own tabs: the tab moves next to its new
/// neighbouring tab in the strip, and the subfolders take their new slots.
fn place_tab(
    session: &Entity<ShellSession>,
    tab_id: TabId,
    destination: FolderId,
    source: Option<FolderId>,
    index: usize,
    cx: &mut App,
) -> CoreResult {
    let (target, updates) = {
        let store = session.read(cx).store();
        let with_tab = own_tabs(store, destination);
        let without_tab: Vec<TabId> = with_tab
            .iter()
            .copied()
            .filter(|&tab| tab != tab_id)
            .collect();
        // Slots counted the tab only if it was already one of these tabs.
        let mut subfolders: Vec<Folder> = store
            .folders()
            .folders()
            .iter()
            .filter(|folder| folder.parent == Some(destination))
            .cloned()
            .collect();
        if source == Some(destination) {
            for folder in &mut subfolders {
                folder.tab_slot = reanchor_slot(folder.tab_slot, &with_tab, &without_tab);
            }
        }
        let mut ordered: Vec<&Folder> = subfolders.iter().collect();
        ordered.sort_unstable_by_key(|folder| sibling_key(folder));
        let mut children = Vec::new();
        merge_children(&ordered, &without_tab, &mut children);
        let at = index.min(children.len());
        children.insert(at, FolderChild::Tab(tab_id));

        let previous = children.iter().take(at).rev().find_map(tab_of);
        let next = children.iter().skip(at + 1).find_map(tab_of);
        let strip: Vec<TabId> = store
            .tabs()
            .tabs()
            .iter()
            .map(|tab| tab.id)
            .filter(|&id| id != tab_id)
            .collect();
        let target = match (previous, next) {
            (Some(previous), _) => strip
                .iter()
                .position(|&id| id == previous)
                .map(|index| index + 1),
            (None, Some(next)) => strip.iter().position(|&id| id == next),
            (None, None) => None,
        };
        let updates: Vec<Folder> = slots_of(&children)
            .filter_map(|(id, tab_slot)| {
                let folder = subfolders.iter().find(|folder| folder.id == id)?;
                let current = store.folders().find(id)?;
                (current.tab_slot != tab_slot).then(|| Folder {
                    tab_slot,
                    ..folder.clone()
                })
            })
            .collect();
        (target, updates)
    };
    if let Some(target) = target {
        session.update(cx, |s, cx| s.move_tab(tab_id, target, cx))?;
    }
    upsert_all(session, updates, cx)
}

fn upsert_all(session: &Entity<ShellSession>, updates: Vec<Folder>, cx: &mut App) -> CoreResult {
    for folder in updates {
        session.update(cx, |s, cx| s.upsert_folder(folder, cx))?;
    }
    Ok(())
}

/// The tab a child row holds, if it is a tab.
const fn tab_of(child: &FolderChild) -> Option<TabId> {
    match *child {
        FolderChild::Tab(id) => Some(id),
        FolderChild::Folder(_) => None,
    }
}

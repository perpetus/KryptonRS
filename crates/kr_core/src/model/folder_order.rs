//! One ordered list of a folder's subfolders and own tabs.
//!
//! A nested folder's [`Folder::tab_slot`] counts the parent's own tabs, in
//! tab-strip order, that show above it, so tabs and subfolders can be mixed
//! in any order. Slot 0 keeps a subfolder above every own tab, so folders
//! that predate slots keep their order. Root folders ignore the slot.
//!
//! When the parent's own tabs change for any other reason (a tab closes,
//! leaves, joins or moves), a subfolder stays directly after the tab that
//! was above it: [`reanchor_slot`].

use crate::core::ids::{FolderId, TabId};
use crate::model::folder::Folder;
use crate::model::tabs::{Tab, TabFlag};

/// An item directly inside a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderChild {
    Folder(FolderId),
    Tab(TabId),
}

/// The key that orders a folder among its siblings.
#[must_use]
pub const fn sibling_key(folder: &Folder) -> (usize, usize, FolderId) {
    let slot = if folder.parent.is_some() {
        folder.tab_slot
    } else {
        0
    };
    (slot, folder.order, folder.id)
}

/// Whether `tab` is shown as one of `container`'s own tabs.
#[must_use]
pub fn is_own_tab(tab: &Tab, container: FolderId) -> bool {
    tab.folder == Some(container) && !tab.flags.has(TabFlag::Favorite)
}

/// Appends `container`'s direct subfolders in display order.
pub fn subfolders_in_order<'a>(
    folders: &'a [Folder],
    container: FolderId,
    out: &mut Vec<&'a Folder>,
) {
    out.clear();
    out.extend(
        folders
            .iter()
            .filter(|folder| folder.parent == Some(container)),
    );
    out.sort_unstable_by_key(|folder| sibling_key(folder));
}

/// Merges ordered subfolders and own tabs into `out`. A subfolder with slot
/// `n` shows directly before own tab `n`, or after the last one.
pub fn merge_children(subfolders: &[&Folder], own_tabs: &[TabId], out: &mut Vec<FolderChild>) {
    out.clear();
    let mut pending = subfolders.iter().peekable();
    for (count, &tab) in own_tabs.iter().enumerate() {
        while let Some(folder) = pending.next_if(|folder| folder.tab_slot <= count) {
            out.push(FolderChild::Folder(folder.id));
        }
        out.push(FolderChild::Tab(tab));
    }
    out.extend(pending.map(|folder| FolderChild::Folder(folder.id)));
}

/// The slot each subfolder takes in `children`: how many tabs precede it.
pub fn slots_of(children: &[FolderChild]) -> impl Iterator<Item = (FolderId, usize)> + '_ {
    let mut tabs = 0_usize;
    children.iter().filter_map(move |child| match *child {
        FolderChild::Tab(_) => {
            tabs += 1;
            None
        }
        FolderChild::Folder(id) => Some((id, tabs)),
    })
}

/// Keeps a subfolder directly after the own tab that was above it when the
/// parent's own tabs change from `before` to `after`. If that tab is gone,
/// the nearest earlier surviving tab anchors it; with none, it moves to the
/// top.
#[must_use]
pub fn reanchor_slot(slot: usize, before: &[TabId], after: &[TabId]) -> usize {
    before
        .get(..slot.min(before.len()))
        .unwrap_or_default()
        .iter()
        .rev()
        .find_map(|anchor| after.iter().position(|tab| tab == anchor))
        .map_or(0, |index| index + 1)
}

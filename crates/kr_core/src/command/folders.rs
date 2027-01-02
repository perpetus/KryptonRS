//! Folder command policy.

use super::{CommandSpec, HookPolicy::ObserveOnly};
use crate::model::folder::FolderCommandKind;

pub(super) const fn spec(kind: FolderCommandKind) -> CommandSpec {
    let name = match kind {
        FolderCommandKind::Create => "folders.create",
        FolderCommandKind::Rename => "folders.rename",
        FolderCommandKind::Collapse => "folders.collapse",
        FolderCommandKind::Move => "folders.move",
        FolderCommandKind::MoveTab => "folders.move_tab",
        FolderCommandKind::Unpack => "folders.unpack",
        FolderCommandKind::Delete => "folders.delete",
        FolderCommandKind::NewTab => "folders.new_tab",
        FolderCommandKind::SetLive => "folders.set_live",
        FolderCommandKind::RefreshLive => "folders.refresh_live",
        FolderCommandKind::RestoreLiveItems => "folders.restore_live_items",
    };
    super::spec(name, ObserveOnly)
}

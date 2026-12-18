use crate::core::ids::{FolderId, SpaceId, TabId};

/// The root folder counts as the first level.
pub const MAX_FOLDER_DEPTH: usize = 5;

/// Source of a live folder's entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LiveFolderProvider {
    #[default]
    Off,
    Rss,
    PullRequests,
    Issues,
}

/// A folder in the browser's workspace tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: FolderId,
    pub space: Option<SpaceId>,
    pub parent: Option<FolderId>,
    pub name: String,
    pub glyph: String,
    pub order: usize,
    /// How many of the parent folder's own tabs show above this folder; see
    /// [`crate::model::folder_order`]. Root folders ignore it.
    pub tab_slot: usize,
    pub collapsed: bool,
    pub live_kind: LiveFolderProvider,
    pub live_source: String,
    pub live_interval_minutes: u32,
    pub live_max_items: u32,
    pub live_status: String,
    pub live_supported: bool,
}

/// Operation requested of the browser's folder tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum FolderCommandKind {
    #[default]
    Create,
    Rename,
    Collapse,
    Move,
    MoveTab,
    Unpack,
    Delete,
    NewTab,
    SetLive,
    RefreshLive,
    RestoreLiveItems,
}

/// An intent that borrows the submitted folder name, glyph and source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderCommand<'a> {
    pub kind: FolderCommandKind,
    pub folder: Option<FolderId>,
    pub parent: Option<FolderId>,
    pub tab: Option<TabId>,
    pub space: Option<SpaceId>,
    pub index: usize,
    /// For `Move` and `MoveTab` into a folder: the item's position among
    /// that folder's subfolders and own tabs together. `None` keeps the
    /// browser's default placement.
    pub child_index: Option<usize>,
    pub name: &'a str,
    pub glyph: &'a str,
    pub collapsed: bool,
    pub live_kind: LiveFolderProvider,
    pub live_source: &'a str,
    pub live_interval_minutes: u32,
    pub live_max_items: u32,
}

impl Default for FolderCommand<'_> {
    fn default() -> Self {
        Self {
            kind: FolderCommandKind::Create,
            folder: None,
            parent: None,
            tab: None,
            space: None,
            index: 0,
            child_index: None,
            name: "",
            glyph: "",
            collapsed: false,
            live_kind: LiveFolderProvider::Off,
            live_source: "",
            live_interval_minutes: 30,
            live_max_items: 20,
        }
    }
}

use std::sync::Arc;

use crate::core::{
    color::Color,
    flags::{Flag, Flags},
    ids::{FolderId, ImageId, SpaceId, TabId},
};

/// Browser-supplied tab state. Bit 10 belongs to the excluded panel feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TabFlag {
    Pinned = 1 << 0,
    Favorite = 1 << 1,
    Loading = 1 << 2,
    Audible = 1 << 3,
    Muted = 1 << 4,
    Crashed = 1 << 5,
    Recording = 1 << 6,
    Capturing = 1 << 7,
    Attention = 1 << 8,
    Sleeping = 1 << 9,
    AwayFromPin = 1 << 11,
    /// Krypton's own new tab page, which the interface draws.
    StartPage = 1 << 12,
}

impl Flag for TabFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A command on a window's tabs, from the New Tab menu or a browser shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabCommand {
    Search,
    CleanUp,
    CloseDuplicates,
    CloseAll,
}

/// A browser tab with its placement and presentation data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub space: Option<SpaceId>,
    pub flags: Flags<TabFlag>,
    pub title: Arc<str>,
    pub url: String,
    pub favicon: Option<ImageId>,
    pub folder: Option<FolderId>,
    pub page_color: Color,
}

/// Describes the information available for a tab preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TabPreviewFlag {
    MemoryKnown = 1 << 0,
    Sleeping = 1 << 1,
    Sample = 1 << 2,
    MemoryEstimated = 1 << 3,
    LabelsProvided = 1 << 4,
    NoImage = 1 << 5,
}

impl Flag for TabPreviewFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Thumbnail and labels supplied by the browser for a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabPreviewData {
    pub thumbnail: Option<ImageId>,
    pub memory_usage_bytes: u64,
    pub flags: Flags<TabPreviewFlag>,
    pub title: String,
    pub domain: String,
    pub memory_text: String,
    pub status: String,
}

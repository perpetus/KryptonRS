use crate::core::{
    flags::{Flag, Flags},
    ids::{ImageId, LibraryItemId},
};

/// One of the Library's persistent sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LibrarySection {
    Media,
    Downloads,
    Boosts,
    Spaces,
    #[default]
    History,
    Routing,
}

/// The number of Library sections.
pub const LIBRARY_SECTION_COUNT: usize = 6;

impl LibrarySection {
    /// Index into arrays ordered by Library section.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Visibility and loading status reported for a Library section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LibrarySectionFlag {
    Hidden = 1 << 0,
    Enabled = 1 << 1,
    Loading = 1 << 2,
}

impl Flag for LibrarySectionFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Presentation flags for a Library row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LibraryItemFlag {
    Video = 1 << 0,
    File = 1 << 1,
    Enabled = 1 << 2,
    /// A video that the browser can play.
    Plays = 1 << 3,
}

impl Flag for LibraryItemFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Browser operation requested from the Library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LibraryCommand {
    Open,
    Enable,
    Toggle,
    Remove,
    Create,
    MoreFromSite,
    ForgetSite,
    ClearDownloads,
    EditBoost,
    CopyBoost,
    OpenBackground,
    /// Turns the whole section off.
    Disable,
    ShowInFolder,
    CopyFile,
}

/// An item in the browser-published Library catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryItem {
    pub id: LibraryItemId,
    pub section: LibrarySection,
    pub flags: Flags<LibraryItemFlag>,
    pub title: String,
    pub subtitle: String,
    pub group: String,
    pub image: Option<ImageId>,
    pub time_ms: i64,
    pub site: String,
    pub folder_key: String,
    pub folder_name: String,
    /// The media file itself, for dragging it out. Empty for other items.
    pub file_path: String,
    /// The app that opens the file. Empty when it is unknown.
    pub opener: String,
}

/// A pending confirmation tied to the Library query that produced it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryConfirmation {
    pub serial: u64,
    pub history_generation: u64,
    pub section: LibrarySection,
    pub item: Option<LibraryItemId>,
    pub command: LibraryCommand,
}

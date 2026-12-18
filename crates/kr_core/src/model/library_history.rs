/// Browser source for matching history entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum HistorySource {
    #[default]
    History,
    Archive,
}

/// Selected ordering for history results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum HistorySort {
    #[default]
    Date,
    Site,
    MostVisited,
    LastVisited,
}

/// Relative date filter for Library records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LibraryWhen {
    #[default]
    AnyTime,
    Today,
    Last7Days,
    Last30Days,
}

/// Browser categorization of a downloaded file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum DownloadFileGroup {
    #[default]
    Other,
    Image,
    Video,
    Audio,
    Document,
    Archive,
    App,
}

/// Filter control selected by the Library user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LibraryFilter {
    When,
    HistorySort,
    HistorySource,
    DownloadGroup,
    MediaFolder,
    ClearSite,
}

/// A time range with an inclusive start and exclusive end, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LibraryTimeRange {
    pub start: Option<i64>,
    pub end: Option<i64>,
}

impl LibraryTimeRange {
    /// A range without a start leaves all dates eligible.
    #[must_use]
    pub fn contains(self, time: i64) -> bool {
        self.start
            .is_none_or(|start| time >= start && self.end.is_none_or(|end| time < end))
    }
}

/// Progress of the Library's current history query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryHistoryState {
    pub generation: u64,
    pub site: String,
    pub source: HistorySource,
    pub sort: HistorySort,
    pub range: LibraryTimeRange,
    pub query_pending: bool,
    pub loading: bool,
    pub paging: bool,
    pub has_more: bool,
    pub failed: bool,
}

/// Operations available from the browser while the Library is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LibraryCapabilities {
    pub history: bool,
    pub boosts: bool,
    pub move_spaces: bool,
    pub move_tabs: bool,
    pub edit_spaces: bool,
    pub edit_themes: bool,
}

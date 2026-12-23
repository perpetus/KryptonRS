//! Library rail order, list rows, history headings and media filters.

use crate::core::ids::{DownloadId, LibraryItemId};
use crate::metrics::library as tokens;
use crate::model::{
    library::{LibraryItem, LibrarySection, LibrarySectionFlag},
    library_history::{HistorySort, HistorySource, LibraryWhen},
    ui_text::library::LibraryText,
};
use crate::presentation::library::{
    dates::{LibraryCalendar, LibraryDayLabel, library_day_label, library_range},
    downloads::{DownloadRow, present_download},
    search::library_search_matches,
};
use crate::state::library::LibraryState;

/// The shared source's rail order is independent of the model discriminants.
pub const LIBRARY_RAIL_ORDER: [LibrarySection; 6] = [
    LibrarySection::Routing,
    LibrarySection::Media,
    LibrarySection::Downloads,
    LibrarySection::Boosts,
    LibrarySection::Spaces,
    LibrarySection::History,
];

/// Hide sections according to the browser's current capabilities.
pub fn library_sections(state: &LibraryState) -> impl Iterator<Item = LibrarySection> + '_ {
    LIBRARY_RAIL_ORDER
        .into_iter()
        .filter(|&section| !state.hidden(section))
}

/// Stable localizable caption for each rail entry.
#[must_use]
pub const fn library_section_text(section: LibrarySection) -> LibraryText {
    match section {
        LibrarySection::Media => LibraryText::LibraryMedia,
        LibrarySection::Downloads => LibraryText::LibraryDownloads,
        LibrarySection::Boosts => LibraryText::LibraryBoosts,
        LibrarySection::Spaces => LibraryText::LibrarySpaces,
        LibrarySection::History => LibraryText::LibraryHistory,
        LibrarySection::Routing => LibraryText::LibraryRouting,
    }
}

/// Reserve the section's header and two rows for routing editor controls.
#[must_use]
pub const fn routing_form_max_height(client_height: f32) -> f32 {
    (client_height * tokens::MAX_CLIENT_FRACTION
        - tokens::HEADER_PADDING_TOP
        - tokens::ROW_HEIGHT * 2.0)
        .max(0.0)
}

/// Stable, disjoint row identities preserve the full-width browser IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibraryRowKey {
    Heading(usize),
    Download(DownloadId),
    Item(LibraryItemId),
}

/// A generated calendar heading or a grouping label supplied by the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryHeading<'a> {
    Browser(&'a str),
    Day(LibraryDayLabel),
}

/// One row or tile of the selected section.
#[derive(Clone, Copy, Debug)]
pub enum LibraryRow<'a> {
    Heading {
        ordinal: usize,
        title: LibraryHeading<'a>,
    },
    Download(DownloadRow<'a>),
    Item(&'a LibraryItem),
}

impl LibraryRow<'_> {
    /// Row identity for stable rendering and focus.
    #[must_use]
    pub const fn key(self) -> LibraryRowKey {
        match self {
            Self::Heading { ordinal, .. } => LibraryRowKey::Heading(ordinal),
            Self::Download(row) => LibraryRowKey::Download(row.value.id),
            Self::Item(item) => LibraryRowKey::Item(item.id),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum HeadingSource {
    Browser,
    Day(LibraryDayLabel),
}

impl HeadingSource {
    fn label(self, item: &LibraryItem) -> LibraryHeading<'_> {
        match self {
            Self::Browser => LibraryHeading::Browser(&item.group),
            Self::Day(day) => LibraryHeading::Day(day),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum RowSource {
    Download(usize),
    Item {
        index: usize,
        heading: Option<HeadingSource>,
    },
}

/// Position of an item or emitted heading in the cached section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryRowIndex {
    Heading { item: usize, ordinal: usize },
    Item(usize),
}

/// Build displayed row positions by comparing adjacent resolved item labels.
///
/// Supply one label per item, including `None` for ungrouped items. The view
/// resolves the date labels for the current locale, then rebuilds these
/// positions when the items or labels change. The buffer owns no text.
pub fn resolve_library_headings<'item, 'label>(
    headings: impl IntoIterator<Item = Option<LibraryHeading<'item>>>,
    mut resolve: impl FnMut(LibraryHeading<'item>) -> &'label str,
    out: &mut Vec<LibraryRowIndex>,
) {
    out.clear();
    let mut previous = "";
    let mut ordinal = 0;
    for (item, heading) in headings.into_iter().enumerate() {
        let label = heading.map_or("", &mut resolve);
        if !label.is_empty() && label != previous {
            out.push(LibraryRowIndex::Heading { item, ordinal });
            ordinal += 1;
        }
        previous = label;
        out.push(LibraryRowIndex::Item(item));
    }
}

/// Reusable buffers for one open Library section.
#[derive(Debug, Default)]
pub struct LibraryRows {
    rows: Vec<RowSource>,
    tiles: Vec<usize>,
    media_folders: Vec<usize>,
    selected_folder: Option<usize>,
    today: i64,
    pub loading: bool,
    pub empty: Option<LibraryText>,
    pub media_opt_in: bool,
}

impl LibraryRows {
    /// Rebuild after Library/filter changes, with the caller's sampled local time.
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices and row indices are generated from these exact section arrays and item slices"
    )]
    pub fn rebuild(
        &mut self,
        state: &LibraryState,
        calendar: &dyn LibraryCalendar,
        now_unix_seconds: i64,
    ) {
        self.rows.clear();
        self.tiles.clear();
        self.media_folders.clear();
        self.selected_folder = None;
        self.loading = false;
        self.empty = None;
        self.media_opt_in = false;
        if !state.open {
            return;
        }
        let flags = state.section_flags(state.section);
        self.loading = flags.has(LibrarySectionFlag::Loading);
        let query = &state.queries[state.section.index()];
        let items = state.items(state.section);
        let when = state.when[state.section.index()];
        match state.section {
            LibrarySection::Media => self.rebuild_media(
                items,
                query,
                &state.media_folder,
                flags.has(LibrarySectionFlag::Enabled),
            ),
            LibrarySection::Downloads => {
                self.rebuild_downloads(state, query, when, calendar, now_unix_seconds);
            }
            LibrarySection::Spaces => {}
            LibrarySection::Routing => {
                self.rows
                    .extend(items.iter().enumerate().filter_map(|(index, item)| {
                        item_matches(item, query).then_some(RowSource::Item {
                            index,
                            heading: None,
                        })
                    }));
                if self.rows.is_empty() {
                    self.empty = Some(if query.is_empty() {
                        LibraryText::LibraryRoutingEmpty
                    } else {
                        LibraryText::LibraryRoutingNoResults
                    });
                }
            }
            LibrarySection::Boosts | LibrarySection::History => {
                self.rebuild_history_or_boosts(state, calendar, now_unix_seconds);
            }
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices and row indices are generated from these exact section arrays and item slices"
    )]
    fn rebuild_media(&mut self, items: &[LibraryItem], query: &str, folder: &str, enabled: bool) {
        if !enabled {
            self.media_opt_in = true;
            self.loading = false;
            return;
        }
        for (index, item) in items.iter().enumerate() {
            if !item.folder_key.is_empty()
                && !self
                    .media_folders
                    .iter()
                    .any(|&old| items[old].folder_key == item.folder_key)
            {
                self.media_folders.push(index);
            }
        }
        if self.media_folders.len() >= 2 {
            self.selected_folder = self
                .media_folders
                .iter()
                .copied()
                .find(|&index| items[index].folder_key == folder);
        }
        self.tiles
            .extend(items.iter().enumerate().filter_map(|(index, item)| {
                (self
                    .selected_folder
                    .is_none_or(|selected| items[selected].folder_key == item.folder_key)
                    && item_matches(item, query))
                .then_some(index)
            }));
        self.empty = if self.loading {
            Some(LibraryText::LibraryMediaLoading)
        } else if self.tiles.is_empty() {
            Some(if query.is_empty() && self.selected_folder.is_none() {
                LibraryText::LibraryMediaEmpty
            } else {
                LibraryText::LibraryNoMatches
            })
        } else {
            None
        };
    }

    fn rebuild_downloads(
        &mut self,
        state: &LibraryState,
        query: &str,
        when: LibraryWhen,
        calendar: &dyn LibraryCalendar,
        now_unix_seconds: i64,
    ) {
        let range = library_range(when, now_unix_seconds, calendar);
        self.rows
            .extend(
                state
                    .downloads()
                    .iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(index, download)| {
                        let row = present_download(download)?;
                        ((library_search_matches(&row.value.file_name, query)
                            || library_search_matches(&row.value.source_host, query))
                            && state.download_groups.accepts(row.value.file_group)
                            && range.contains(row.value.time_ms))
                        .then_some(RowSource::Download(index))
                    }),
            );
        if self.rows.is_empty() {
            self.empty = Some(
                if query.is_empty()
                    && state.download_groups.is_empty()
                    && when == LibraryWhen::AnyTime
                {
                    LibraryText::LibraryDownloadsEmpty
                } else {
                    LibraryText::LibraryNoMatches
                },
            );
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices and row indices are generated from these exact section arrays and item slices"
    )]
    fn rebuild_history_or_boosts(
        &mut self,
        state: &LibraryState,
        calendar: &dyn LibraryCalendar,
        now_unix_seconds: i64,
    ) {
        let history = state.section == LibrarySection::History;
        let history_state = state
            .capabilities
            .history
            .then_some(&state.history)
            .filter(|_| history);
        if let Some(history) = history_state.filter(|history| history.loading || history.failed) {
            self.loading = history.loading;
            self.empty = Some(if history.loading {
                LibraryText::LibraryHistoryLoading
            } else {
                LibraryText::LibraryHistoryFailed
            });
            return;
        }
        if history && let Some(today) = calendar.local_date(now_unix_seconds) {
            self.today = today.days_since_epoch();
        }
        let query = &state.queries[state.section.index()];
        for (index, item) in state.items(state.section).iter().enumerate() {
            if !history && !item_matches(item, query) {
                continue;
            }
            let mut heading = (!item.group.is_empty()).then_some(HeadingSource::Browser);
            // The source falls back to the browser group if a dated record
            // cannot be converted. Most/last-visited sorts use no headings.
            if history
                && item.time_ms > 0
                && history_state.is_none_or(|state| state.sort == HistorySort::Date)
            {
                if let Some(date) = calendar.local_date(item.time_ms / 1000) {
                    let day = library_day_label(date, self.today - date.days_since_epoch());
                    heading = Some(HeadingSource::Day(day));
                }
            } else if history_state.is_some_and(|state| {
                matches!(
                    state.sort,
                    HistorySort::MostVisited | HistorySort::LastVisited
                )
            }) {
                heading = None;
            }
            // Boosts form one list by name, without the browser's groups.
            let heading = heading.filter(|_| history);
            self.rows.push(RowSource::Item { index, heading });
        }
        if !history {
            let items = state.items(state.section);
            self.rows.sort_by_cached_key(|row| match *row {
                RowSource::Item { index, .. } => items
                    .get(index)
                    .map(|item| (item.title.to_lowercase(), item.subtitle.to_lowercase())),
                RowSource::Download(_) => None,
            });
        }
        if self.rows.is_empty() && !self.loading {
            let filtered_history = history_state.is_some_and(|history| {
                !history.site.is_empty()
                    || state.when[state.section.index()] != LibraryWhen::AnyTime
            });
            self.empty = Some(if !query.is_empty() || filtered_history {
                LibraryText::LibraryNoMatches
            } else if !history {
                LibraryText::LibraryBoostsEmpty
            } else if history_state.is_some_and(|history| history.source == HistorySource::Archive)
            {
                LibraryText::LibraryArchiveEmpty
            } else {
                LibraryText::LibraryHistoryEmpty
            });
        }
    }

    /// The folders for the media picker, in the browser's first-seen order.
    pub fn media_folders<'a>(
        &'a self,
        state: &'a LibraryState,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.media_folders
            .iter()
            .filter_map(|&index| state.items(LibrarySection::Media).get(index))
            .map(|item| (item.folder_key.as_str(), item.folder_name.as_str()))
    }

    /// Selected media filter only when at least two folders exist.
    #[must_use]
    pub fn selected_media_folder<'a>(&self, state: &'a LibraryState) -> Option<&'a str> {
        let index = self.selected_folder?;
        state
            .items(LibrarySection::Media)
            .get(index)
            .map(|item| item.folder_key.as_str())
    }

    /// Media tiles in the browser's order after the local filters.
    pub fn tiles<'a>(&'a self, state: &'a LibraryState) -> impl Iterator<Item = &'a LibraryItem> {
        self.tiles
            .iter()
            .filter_map(|&index| state.items(LibrarySection::Media).get(index))
    }

    /// One unresolved label per item, including rows that reset the group.
    pub fn headings<'a>(
        &self,
        state: &'a LibraryState,
    ) -> impl ExactSizeIterator<Item = Option<LibraryHeading<'a>>> {
        let items = state.items(state.section);
        self.rows.iter().map(move |row| match *row {
            RowSource::Item { index, heading } => Some(heading?.label(items.get(index)?)),
            RowSource::Download(_) => None,
        })
    }

    /// Borrow a displayed row indexed by [`resolve_library_headings`].
    #[must_use]
    pub fn row_at<'a>(
        &self,
        state: &'a LibraryState,
        row: LibraryRowIndex,
    ) -> Option<LibraryRow<'a>> {
        let items = state.items(state.section);
        match row {
            LibraryRowIndex::Heading { item, ordinal } => {
                let RowSource::Item { index, heading } = *self.rows.get(item)? else {
                    return None;
                };
                Some(LibraryRow::Heading {
                    ordinal,
                    title: heading?.label(items.get(index)?),
                })
            }
            LibraryRowIndex::Item(item) => match *self.rows.get(item)? {
                RowSource::Download(index) => {
                    present_download(state.downloads().get(index)?).map(LibraryRow::Download)
                }
                RowSource::Item { index, .. } => items.get(index).map(LibraryRow::Item),
            },
        }
    }

    /// Number of cached items before adding section headings.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the list buffer has any rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

fn item_matches(item: &LibraryItem, query: &str) -> bool {
    library_search_matches(&item.title, query)
        || library_search_matches(&item.subtitle, query)
        || library_search_matches(&item.group, query)
}

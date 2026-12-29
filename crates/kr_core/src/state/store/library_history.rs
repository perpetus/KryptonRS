//! History query generations, filters and confirmations
//! (`library_history_controller.cpp`).

use crate::{
    core::{
        flags::{Flag, Flags},
        ids::LibraryItemId,
        result::{Error, ErrorCode, Result},
    },
    model::{
        library::{LibraryCommand, LibraryConfirmation, LibrarySection},
        library_history::{
            DownloadFileGroup, HistorySort, HistorySource, LibraryTimeRange, LibraryWhen,
        },
    },
    presentation::library::dates::{LibraryCalendar, library_range},
    state::store::{Changes, Dirty, Store, change, library::LibraryRequest},
};

/// Status bits the browser reports for a history query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LibraryHistoryFlag {
    Loading = 1 << 0,
    HasMore = 1 << 1,
    Failed = 1 << 2,
}

impl Flag for LibraryHistoryFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// One history request, tied to the generation that must match its reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryHistoryQuery {
    pub generation: u64,
    pub source: HistorySource,
    pub sort: HistorySort,
    pub range: LibraryTimeRange,
    pub text: String,
    pub site: String,
}

/// A filter choice made in the Library's filter panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryFilterChange {
    When(LibraryWhen),
    HistorySort(HistorySort),
    HistorySource(HistorySource),
    /// Adds or removes one file type.
    DownloadGroup(DownloadFileGroup),
    /// Adds or removes one folder.
    MediaFolder(String),
    ClearSite,
}

impl Store {
    pub(super) fn invalidate_library_history(&mut self) {
        if !self.library.capabilities.history {
            return;
        }
        let history = &mut self.library.history;
        history.generation = history.generation.wrapping_add(1);
        history.query_pending = true;
        history.loading = true;
        history.paging = false;
        history.has_more = false;
        history.failed = false;
        self.library.confirmation = None;
        self.library.revision = self.library.revision.wrapping_add(1);
    }

    /// Takes the one pending query while History is shown.
    pub fn take_library_history_query(
        &mut self,
        calendar: Option<&dyn LibraryCalendar>,
        now_unix_seconds: i64,
    ) -> Option<LibraryHistoryQuery> {
        let library = &mut self.library;
        if !library.open
            || library.section != LibrarySection::History
            || !library.history.query_pending
        {
            return None;
        }
        let when = library.when(LibrarySection::History);
        let text = library.query(LibrarySection::History).to_owned();
        let history = &mut library.history;
        history.query_pending = false;
        history.range = calendar.map_or_else(LibraryTimeRange::default, |calendar| {
            library_range(when, now_unix_seconds, calendar)
        });
        Some(LibraryHistoryQuery {
            generation: history.generation,
            source: history.source,
            sort: history.sort,
            range: history.range,
            text,
            site: history.site.clone(),
        })
    }

    /// Applies a status reply that belongs to the current query.
    pub fn set_library_history_state(
        &mut self,
        generation: u64,
        flags: Flags<LibraryHistoryFlag>,
        site: &str,
    ) -> Changes {
        let library = &mut self.library;
        let history = &mut library.history;
        if !library.open
            || library.section != LibrarySection::History
            || history.query_pending
            || history.generation != generation
        {
            return Changes::EMPTY;
        }
        let loading = flags.has(LibraryHistoryFlag::Loading);
        history.paging = history.paging && loading;
        history.loading = loading && !history.paging;
        history.has_more = flags.has(LibraryHistoryFlag::HasMore);
        history.failed = flags.has(LibraryHistoryFlag::Failed);
        site.clone_into(&mut history.site);
        library.revision = library.revision.wrapping_add(1);
        Dirty::Library.into()
    }

    /// Starts loading the next page if the shown query has one.
    pub fn next_library_page(&mut self) -> Option<(Changes, u64)> {
        let library = &mut self.library;
        let history = &mut library.history;
        if !library.open
            || library.section != LibrarySection::History
            || history.query_pending
            || history.loading
            || history.paging
            || !history.has_more
        {
            return None;
        }
        history.paging = true;
        library.revision = library.revision.wrapping_add(1);
        Some((Dirty::Library.into(), history.generation))
    }

    /// Applies a filter that the current section supports.
    pub fn set_library_filter(&mut self, filter: LibraryFilterChange) -> Changes {
        let library = &mut self.library;
        if !library.open {
            return Changes::EMPTY;
        }
        let section = library.section;
        let history = section == LibrarySection::History && library.capabilities.history;
        match filter {
            LibraryFilterChange::When(when) => {
                if !history && section != LibrarySection::Downloads {
                    return Changes::EMPTY;
                }
                library.set_when(section, when);
            }
            LibraryFilterChange::HistorySort(sort) => {
                if !history || !history_sort_allowed(library.history.source, sort) {
                    return Changes::EMPTY;
                }
                library.history.sort = sort;
            }
            LibraryFilterChange::HistorySource(source) => {
                if !history {
                    return Changes::EMPTY;
                }
                library.history.source = source;
                library.history.site.clear();
                if !history_sort_allowed(source, library.history.sort) {
                    library.history.sort = HistorySort::Date;
                }
            }
            LibraryFilterChange::DownloadGroup(group) => {
                if section != LibrarySection::Downloads {
                    return Changes::EMPTY;
                }
                library.download_groups.toggle(group);
            }
            LibraryFilterChange::MediaFolder(key) => {
                if section != LibrarySection::Media {
                    return Changes::EMPTY;
                }
                library.media_folders.toggle(key);
            }
            LibraryFilterChange::ClearSite => {
                if !history {
                    return Changes::EMPTY;
                }
                library.history.site.clear();
            }
        }
        if history {
            self.invalidate_library_history();
        } else {
            library.revision = library.revision.wrapping_add(1);
        }
        Dirty::Library.into()
    }

    /// Opens one confirmation for a destructive command.
    pub fn confirm_library_command(
        &mut self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
    ) -> Result<Changes> {
        if !self.library_needs_confirmation(section, item, command)
            || self.library.confirmation.is_some()
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Library action cannot be confirmed",
            ));
        }
        let library = &mut self.library;
        library.confirmation_serial = library.confirmation_serial.wrapping_add(1);
        library.confirmation = Some(LibraryConfirmation {
            serial: library.confirmation_serial,
            history_generation: library.history.generation,
            section,
            item,
            command,
        });
        library.revision = library.revision.wrapping_add(1);
        Ok(Dirty::Library.into())
    }

    /// Closes the matching confirmation and checks the command again.
    pub fn resolve_library_confirmation(
        &mut self,
        serial: u64,
        accepted: bool,
    ) -> (Changes, Option<LibraryRequest>) {
        let Some(pending) = self
            .library
            .confirmation
            .take_if(|pending| pending.serial == serial)
        else {
            return (Changes::EMPTY, None);
        };
        self.library.revision = self.library.revision.wrapping_add(1);
        let current = pending.section != LibrarySection::History
            || pending.history_generation == self.library.history.generation;
        let request = (accepted
            && current
            && self.library_needs_confirmation(pending.section, pending.item, pending.command))
        .then_some(LibraryRequest {
            section: pending.section,
            item: pending.item,
            command: pending.command,
        });
        (change(Dirty::Library, true), request)
    }
}

/// Archived tabs have no visit counts, so they sort by date or site only.
#[must_use]
pub const fn history_sort_allowed(source: HistorySource, sort: HistorySort) -> bool {
    matches!(source, HistorySource::History)
        || matches!(sort, HistorySort::Date | HistorySort::Site)
}

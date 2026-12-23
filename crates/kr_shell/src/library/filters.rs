//! The filter groups each section offers and their current choices.

use gpui::SharedString;
use kr_core::{
    model::{
        library::LibrarySection,
        library_history::{DownloadFileGroup, HistorySort, HistorySource, LibraryWhen},
        ui_text::library::LibraryText,
    },
    state::{
        library::LibraryState,
        store::{LibraryFilterChange, history_sort_allowed},
    },
};
use kr_i18n::t;

pub(super) struct FilterOption {
    pub(super) label: SharedString,
    pub(super) change: LibraryFilterChange,
    pub(super) active: bool,
    pub(super) enabled: bool,
}

pub(super) struct FilterGroup {
    pub(super) title: SharedString,
    /// Choosing one option drops the others in the group.
    pub(super) exclusive: bool,
    pub(super) options: Vec<FilterOption>,
}

fn text(key: LibraryText) -> SharedString {
    kr_i18n::text(key.fluent_id())
}

/// Choosing the active period again removes it.
fn when_group(title: SharedString, current: LibraryWhen) -> FilterGroup {
    let options = [
        (LibraryWhen::Today, LibraryText::LibraryToday),
        (LibraryWhen::Last7Days, LibraryText::LibraryLast7Days),
        (LibraryWhen::Last30Days, LibraryText::LibraryLast30Days),
    ]
    .map(|(when, label)| {
        let active = when == current;
        FilterOption {
            label: text(label),
            change: LibraryFilterChange::When(if active { LibraryWhen::AnyTime } else { when }),
            active,
            enabled: true,
        }
    });
    FilterGroup {
        title,
        exclusive: true,
        options: options.into(),
    }
}

fn history_groups(library: &LibraryState) -> Vec<FilterGroup> {
    let history = &library.history;
    let sorts = [
        (HistorySort::Date, LibraryText::LibraryDate),
        (HistorySort::Site, LibraryText::LibrarySite),
        (HistorySort::MostVisited, LibraryText::LibraryMostVisited),
        (HistorySort::LastVisited, LibraryText::LibraryLastVisited),
    ]
    .map(|(sort, label)| {
        let active = sort == history.sort;
        FilterOption {
            label: text(label),
            // One order always applies, so dropping one returns to the first.
            change: LibraryFilterChange::HistorySort(if active { HistorySort::Date } else { sort }),
            active,
            enabled: history_sort_allowed(history.source, sort),
        }
    });
    let sources = [
        (HistorySource::History, LibraryText::LibraryHistory),
        (HistorySource::Archive, LibraryText::LibraryArchive),
    ]
    .map(|(source, label)| {
        let active = source == history.source;
        FilterOption {
            label: text(label),
            change: LibraryFilterChange::HistorySource(if active {
                HistorySource::History
            } else {
                source
            }),
            active,
            enabled: true,
        }
    });
    let mut groups = vec![
        when_group(
            text(LibraryText::LibraryWhen),
            library.when(LibrarySection::History),
        ),
        FilterGroup {
            title: text(LibraryText::LibrarySort),
            exclusive: true,
            options: sorts.into(),
        },
        FilterGroup {
            title: text(LibraryText::LibrarySource),
            exclusive: true,
            options: sources.into(),
        },
    ];
    if !history.site.is_empty() {
        groups.push(FilterGroup {
            title: SharedString::from(history.site.clone()),
            exclusive: true,
            options: vec![FilterOption {
                label: text(LibraryText::LibraryClearSite),
                change: LibraryFilterChange::ClearSite,
                active: false,
                enabled: true,
            }],
        });
    }
    groups
}

fn download_groups(library: &LibraryState) -> Vec<FilterGroup> {
    let types = [
        (DownloadFileGroup::Image, LibraryText::LibraryImages),
        (DownloadFileGroup::Video, LibraryText::LibraryVideos),
        (DownloadFileGroup::Audio, LibraryText::LibraryAudio),
        (DownloadFileGroup::Document, LibraryText::LibraryDocuments),
        (DownloadFileGroup::Archive, LibraryText::LibraryArchives),
        (DownloadFileGroup::App, LibraryText::LibraryApps),
    ]
    .map(|(group, label)| FilterOption {
        label: text(label),
        change: LibraryFilterChange::DownloadGroup(group),
        active: library.download_groups.contains(group),
        enabled: true,
    });
    vec![
        FilterGroup {
            title: text(LibraryText::LibraryFileType),
            exclusive: false,
            options: types.into(),
        },
        when_group(
            t!("library-downloads-when"),
            library.when(LibrarySection::Downloads),
        ),
    ]
}

/// The folders media came from. One folder needs no filter.
fn media_groups(library: &LibraryState) -> Vec<FilterGroup> {
    let mut folders: Vec<(&str, &str)> = Vec::new();
    for item in library.items(LibrarySection::Media) {
        if !item.folder_key.is_empty() && !folders.iter().any(|&(key, _)| key == item.folder_key) {
            folders.push((&item.folder_key, &item.folder_name));
        }
    }
    if folders.len() < 2 {
        return Vec::new();
    }
    let options = folders
        .into_iter()
        .map(|(key, name)| {
            let active = library.media_folder == key;
            FilterOption {
                label: SharedString::from(name.to_owned()),
                change: LibraryFilterChange::MediaFolder(if active {
                    String::new()
                } else {
                    key.to_owned()
                }),
                active,
                enabled: true,
            }
        })
        .collect();
    vec![FilterGroup {
        title: text(LibraryText::LibraryFolder),
        exclusive: true,
        options,
    }]
}

/// The groups `section` offers now. Empty hides its filter button.
pub(super) fn filter_groups(section: LibrarySection, library: &LibraryState) -> Vec<FilterGroup> {
    match section {
        LibrarySection::History if library.capabilities.history => history_groups(library),
        LibrarySection::Downloads => download_groups(library),
        LibrarySection::Media => media_groups(library),
        LibrarySection::History
        | LibrarySection::Boosts
        | LibrarySection::Spaces
        | LibrarySection::Routing => Vec::new(),
    }
}

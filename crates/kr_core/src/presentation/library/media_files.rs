//! The Media section's files after its search and folder filter.

use crate::{
    core::ids::LibraryItemId,
    model::library::{LibraryItem, LibrarySection},
    presentation::library::search::library_search_matches,
    state::library::LibraryState,
};

/// The key and name of each folder that has files, in the files' order.
#[must_use]
pub fn media_folders(state: &LibraryState) -> Vec<(&str, &str)> {
    let mut folders: Vec<(&str, &str)> = Vec::new();
    for item in state.items(LibrarySection::Media) {
        if !item.folder_key.is_empty() && !folders.iter().any(|&(key, _)| key == item.folder_key) {
            folders.push((&item.folder_key, &item.folder_name));
        }
    }
    folders
}

/// Whether the folder filter leaves files out. A single folder has no filter,
/// and a chosen folder without files doesn't count.
#[must_use]
pub fn media_folders_filtered(state: &LibraryState) -> bool {
    let folders = media_folders(state);
    folders.len() >= 2
        && folders
            .iter()
            .any(|&(key, _)| state.media_folders.contains(key))
}

/// The files that the section shows, with their positions among all of them.
pub fn media_files(state: &LibraryState) -> impl Iterator<Item = (usize, &LibraryItem)> {
    let query = state.query(LibrarySection::Media);
    let filtered = media_folders_filtered(state);
    state
        .items(LibrarySection::Media)
        .iter()
        .enumerate()
        .filter(move |(_, item)| {
            (!filtered || state.media_folders.contains(&item.folder_key))
                && library_search_matches(&item.title, query)
        })
}

/// The files before and after one of them.
#[must_use]
pub fn media_neighbors(
    state: &LibraryState,
    item: LibraryItemId,
) -> (Option<LibraryItemId>, Option<LibraryItemId>) {
    let mut files = media_files(state).map(|(_, file)| file.id);
    let mut previous = None;
    while let Some(id) = files.next() {
        if id == item {
            return (previous, files.next());
        }
        previous = Some(id);
    }
    (None, None)
}

/// How long ago a file changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAge {
    Today,
    Yesterday,
    Days(i64),
    Weeks(i64),
}

/// Words the days between a file's date and today. A date in the future is
/// today's.
#[must_use]
pub const fn media_age(days_ago: i64) -> MediaAge {
    match days_ago {
        ..=0 => MediaAge::Today,
        1 => MediaAge::Yesterday,
        2..=6 => MediaAge::Days(days_ago),
        _ => MediaAge::Weeks(days_ago / 7),
    }
}

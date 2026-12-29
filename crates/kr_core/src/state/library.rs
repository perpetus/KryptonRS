use std::collections::HashMap;

use crate::core::{
    flags::Flags,
    ids::{DownloadId, LibraryItemId, MediaId},
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    downloads::{Download, DownloadFlag},
    library::{
        LIBRARY_SECTION_COUNT, LibraryConfirmation, LibraryItem, LibrarySection, LibrarySectionFlag,
    },
    library_history::{DownloadGroupSet, LibraryCapabilities, LibraryHistoryState, LibraryWhen},
    media::{MediaFlag, MediaSession},
    routing::{RoutingDraft, RoutingEditorState},
};
use crate::state::media_preview::{MediaFolders, MediaPreview};

const SECTIONS: [LibrarySection; LIBRARY_SECTION_COUNT] = [
    LibrarySection::Media,
    LibrarySection::Downloads,
    LibrarySection::Boosts,
    LibrarySection::Spaces,
    LibrarySection::History,
    LibrarySection::Routing,
];

/// A media session with UI-local reveal state. The shell delivers the reveal callback.
#[derive(Debug)]
pub struct MediaEntry {
    pub value: MediaSession,
    pub revealed: bool,
    pub reveal_pending: bool,
    pub reveal_generation: u64,
}

/// Browser catalogs and local state for the Library surface.
#[derive(Debug)]
pub struct LibraryState {
    downloads: Vec<Download>,
    media: Vec<MediaEntry>,
    items: [Vec<LibraryItem>; LIBRARY_SECTION_COUNT],
    sections: [Flags<LibrarySectionFlag>; LIBRARY_SECTION_COUNT],
    item_sections: HashMap<LibraryItemId, LibrarySection>,
    pub open: bool,
    pub section: LibrarySection,
    pub revision: u64,
    pub queries: [String; LIBRARY_SECTION_COUNT],
    pub capabilities: LibraryCapabilities,
    pub history: LibraryHistoryState,
    pub when: [LibraryWhen; LIBRARY_SECTION_COUNT],
    pub download_groups: DownloadGroupSet,
    pub media_folders: MediaFolders,
    pub media_preview: Option<MediaPreview>,
    pub confirmation: Option<LibraryConfirmation>,
    pub confirmation_serial: u64,
    pub routing_editor: RoutingEditorState,
    pub download_start_serial: u64,
    /// The section the browser was last told to observe.
    pub(crate) reported: Option<LibrarySection>,
    /// Background opens whose new tabs must not close the Library.
    pub(crate) background_opens: u8,
    /// Sections the user took out of this window's rail.
    rail_hidden: [bool; LIBRARY_SECTION_COUNT],
}

impl Default for LibraryState {
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    fn default() -> Self {
        let mut sections = [Flags::EMPTY; LIBRARY_SECTION_COUNT];
        sections[LibrarySection::Routing.index()] = LibrarySectionFlag::Hidden.into();
        Self {
            downloads: Vec::new(),
            media: Vec::new(),
            items: Default::default(),
            sections,
            item_sections: HashMap::new(),
            open: false,
            section: LibrarySection::History,
            revision: 0,
            queries: Default::default(),
            capabilities: LibraryCapabilities::default(),
            history: LibraryHistoryState::default(),
            when: [LibraryWhen::AnyTime; LIBRARY_SECTION_COUNT],
            download_groups: DownloadGroupSet::default(),
            media_folders: MediaFolders::default(),
            media_preview: None,
            confirmation: None,
            confirmation_serial: 0,
            routing_editor: RoutingEditorState::default(),
            download_start_serial: 0,
            reported: None,
            background_opens: 0,
            rail_hidden: [false; LIBRARY_SECTION_COUNT],
        }
    }
}

impl LibraryState {
    /// Downloads in browser order, newest last.
    #[must_use]
    pub fn downloads(&self) -> &[Download] {
        &self.downloads
    }

    /// Media sessions in browser order, newest last.
    #[must_use]
    pub fn media(&self) -> &[MediaEntry] {
        &self.media
    }

    /// Browser items in one section.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    pub fn items(&self, section: LibrarySection) -> &[LibraryItem] {
        &self.items[section.index()]
    }

    /// Current capabilities of a section.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    pub fn section_flags(&self, section: LibrarySection) -> Flags<LibrarySectionFlag> {
        self.sections[section.index()]
    }

    /// Reads one browser download.
    #[must_use]
    pub fn find_download(&self, id: DownloadId) -> Option<&Download> {
        self.downloads.iter().find(|value| value.id == id)
    }

    /// Applies download progress and records each transition to started.
    pub fn upsert_download(&mut self, mut value: Download) -> Result {
        if !value.progress.is_finite() {
            return Err(Error::new(ErrorCode::InvalidArgument, "Invalid download"));
        }
        value.progress = value.progress.clamp(0.0, 1.0);
        let entry = self.downloads.iter_mut().find(|item| item.id == value.id);
        if value.flags.has(DownloadFlag::Started)
            && entry
                .as_ref()
                .is_none_or(|old| !old.flags.has(DownloadFlag::Started))
        {
            self.download_start_serial = self.download_start_serial.wrapping_add(1);
        }
        if let Some(entry) = entry {
            *entry = value;
        } else {
            self.downloads.push(value);
        }
        self.changed();
        Ok(())
    }

    /// Removes a download from the authoritative list.
    pub fn remove_download(&mut self, id: DownloadId) -> Result {
        let index = self
            .downloads
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown download"))?;
        self.downloads.remove(index);
        self.changed();
        Ok(())
    }

    /// Reads a media session and its current reveal state.
    #[must_use]
    pub fn find_media(&self, id: MediaId) -> Option<&MediaEntry> {
        self.media.iter().find(|entry| entry.value.id == id)
    }

    /// Updates the reveal state of a current session.
    pub fn find_media_mut(&mut self, id: MediaId) -> Option<&mut MediaEntry> {
        self.media.iter_mut().find(|entry| entry.value.id == id)
    }

    /// Sharing reveals immediately. Ordinary playback may be revealed later by the shell.
    pub fn upsert_media(&mut self, mut value: MediaSession) -> Result {
        if value.tab.is_none()
            || !value.position.is_finite()
            || !value.duration.is_finite()
            || !value.playback_rate.is_finite()
            || value.duration < 0.0
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid media session",
            ));
        }
        value.position = value.position.clamp(0.0, value.duration);
        let sharing = value.flags.has(MediaFlag::Sharing);
        if let Some(entry) = self.find_media_mut(value.id) {
            entry.value = value;
            if sharing {
                entry.revealed = true;
                entry.reveal_pending = false;
            } else if !entry.revealed && !entry.value.flags.has(MediaFlag::Playing) {
                entry.reveal_pending = false;
            }
        } else {
            self.media.push(MediaEntry {
                value,
                revealed: sharing,
                reveal_pending: false,
                reveal_generation: 0,
            });
        }
        self.changed();
        Ok(())
    }

    /// Removes a media session.
    pub fn remove_media(&mut self, id: MediaId) -> Result {
        let index = self
            .media
            .iter()
            .position(|entry| entry.value.id == id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown media session"))?;
        self.media.remove(index);
        self.changed();
        Ok(())
    }

    /// Updates the section and falls back if the selected one is now hidden.
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    pub fn set_section(&mut self, section: LibrarySection, flags: Flags<LibrarySectionFlag>) {
        self.sections[section.index()] = flags;
        if self.open && self.hidden(self.section) {
            self.open(None);
        }
        self.changed();
    }

    /// Finds a row in its original browser section.
    #[must_use]
    pub fn find_item(&self, id: LibraryItemId) -> Option<&LibraryItem> {
        let section = self.item_sections.get(&id)?;
        self.items(*section).iter().find(|item| item.id == id)
    }

    /// Inserts or moves a row before its neighbor, or to the end with no neighbor.
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    pub fn upsert_item(&mut self, value: LibraryItem, before: Option<LibraryItemId>) -> Result {
        use LibrarySection::{Boosts, History, Media, Routing};
        if !matches!(value.section, Media | Boosts | History | Routing) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid library item",
            ));
        }
        let known = self.item_sections.get(&value.id).copied();
        if known.is_some_and(|section| section != value.section) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Library item changed section",
            ));
        }
        let list = &mut self.items[value.section.index()];
        let at = if let Some(before) = before {
            list.iter()
                .position(|item| item.id == before)
                .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown library item"))?
        } else {
            list.len()
        };
        if let Some(from) = list.iter().position(|item| item.id == value.id) {
            list[from] = value;
            if from + 1 < at {
                list[from..at].rotate_left(1);
            } else if at < from {
                list[at..=from].rotate_right(1);
            }
        } else {
            self.item_sections.insert(value.id, value.section);
            list.insert(at, value);
        }
        self.changed();
        Ok(())
    }

    /// Removes an item and its section index.
    #[expect(
        clippy::indexing_slicing,
        reason = "Section indices address arrays sized by the section count, and item positions come from the same list"
    )]
    pub fn remove_item(&mut self, id: LibraryItemId) -> Result {
        let section = self
            .item_sections
            .remove(&id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown library item"))?;
        self.items[section.index()].retain(|item| item.id != id);
        self.media_preview.take_if(|preview| preview.item == id);
        self.changed();
        Ok(())
    }

    /// Checks browser-provided visibility of a section.
    #[must_use]
    pub fn hidden(&self, section: LibrarySection) -> bool {
        self.section_flags(section).has(LibrarySectionFlag::Hidden)
    }

    /// Opens on an eligible section, preferring History as the fallback.
    pub fn open(&mut self, requested: Option<LibrarySection>) {
        if let Some(section) = requested {
            if section != LibrarySection::Routing {
                self.routing_editor.open = false;
            }
            if !self.hidden(section) {
                if self.section != section {
                    self.confirmation = None;
                    self.media_preview = None;
                }
                self.section = section;
            }
        }
        if self.hidden(self.section) {
            self.section = LibrarySection::History;
            for section in SECTIONS {
                if !self.hidden(self.section) {
                    break;
                }
                self.section = section;
            }
        }
        self.open = !self.hidden(self.section);
        self.changed();
    }

    /// Closes the Library and releases editing and confirmation state.
    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.background_opens = 0;
            self.confirmation = None;
            self.media_preview = None;
            self.routing_editor.open = false;
            self.changed();
        }
    }

    /// Whether the user took this section out of the rail.
    #[must_use]
    pub fn rail_hidden(&self, section: LibrarySection) -> bool {
        self.rail_hidden
            .get(section.index())
            .copied()
            .unwrap_or_default()
    }

    /// Updates the rail while keeping at least one available section in it.
    pub(crate) fn set_rail_section(&mut self, section: LibrarySection, shown: bool) -> bool {
        let last = !shown
            && !SECTIONS
                .into_iter()
                .any(|other| other != section && !self.hidden(other) && !self.rail_hidden(other));
        let Some(hidden) = self.rail_hidden.get_mut(section.index()) else {
            return false;
        };
        if last || *hidden != shown {
            return false;
        }
        *hidden = !shown;
        self.changed();
        true
    }

    /// Search text kept for one section.
    #[must_use]
    pub fn query(&self, section: LibrarySection) -> &str {
        self.queries.get(section.index()).map_or("", String::as_str)
    }

    pub(crate) fn set_query(&mut self, section: LibrarySection, query: &str) {
        if let Some(value) = self.queries.get_mut(section.index()) {
            query.clone_into(value);
            self.changed();
        }
    }

    /// Date filter kept for one section.
    #[must_use]
    pub fn when(&self, section: LibrarySection) -> LibraryWhen {
        self.when.get(section.index()).copied().unwrap_or_default()
    }

    pub(crate) fn set_when(&mut self, section: LibrarySection, when: LibraryWhen) {
        if let Some(value) = self.when.get_mut(section.index()) {
            *value = when;
        }
    }

    pub(crate) fn edit_route(&mut self, draft: RoutingDraft) {
        self.routing_editor = RoutingEditorState {
            open: true,
            error: false,
            draft,
        };
    }

    pub(crate) fn finish_route(&mut self, saved: bool) {
        self.routing_editor.open = !saved;
        self.routing_editor.error = !saved;
        self.changed();
    }

    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

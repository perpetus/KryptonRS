//! Library visibility, section, routing and item intents
//! (`library_controller.cpp`).

use crate::{
    core::{
        flags::Flags,
        ids::LibraryItemId,
        result::{Error, ErrorCode, Result},
    },
    model::{
        library::{
            LibraryCommand, LibraryItem, LibraryItemFlag, LibrarySection, LibrarySectionFlag,
        },
        library_history::LibraryCapabilities,
        routing::RoutingDraft,
    },
    presentation::library::search::library_has_local_search,
    state::store::{Changes, Dirty, MenuUpdate, Store, change},
};

use super::appearance_editors::AppearanceDismissalSource;

/// Longest search text or routing pattern the browser accepts, in bytes.
pub const LIBRARY_TEXT_MAX_BYTES: usize = 2048;

/// Section observation that the browser must stop and start, in that order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LibraryVisibility {
    pub hidden: Option<LibrarySection>,
    pub shown: Option<LibrarySection>,
}

/// A validated intent for the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryRequest {
    pub section: LibrarySection,
    pub item: Option<LibraryItemId>,
    pub command: LibraryCommand,
}

impl Store {
    /// Records which optional Library operations the browser implements.
    pub fn set_library_capabilities(&mut self, capabilities: LibraryCapabilities) -> Changes {
        let changed = self.library.capabilities != capabilities;
        self.library.capabilities = capabilities;
        change(Dirty::Library, changed)
    }

    /// Reports a section change the browser has not heard about yet. Showing
    /// History starts a new query generation.
    pub fn take_library_visibility(&mut self) -> Option<LibraryVisibility> {
        let visible = self.library.open.then_some(self.library.section);
        if visible == self.library.reported {
            return None;
        }
        let hidden = std::mem::replace(&mut self.library.reported, visible);
        if visible == Some(LibrarySection::History) {
            self.invalidate_library_history();
        }
        Some(LibraryVisibility {
            hidden,
            shown: visible,
        })
    }

    /// Opens or closes the Library. Onboarding owns the window while it shows.
    pub fn toggle_library(&mut self) -> Changes {
        if self.onboarding.open {
            return Changes::EMPTY;
        }
        if self.library.open {
            return self.close_library();
        }
        self.library.open(None);
        Dirty::Library.into()
    }

    /// Opens the Library on a section the browser asked for.
    pub fn show_library(&mut self, section: LibrarySection) -> Result<Changes> {
        let dismissed = self.retire_boost_draft(AppearanceDismissalSource::Library);
        if self.onboarding.open || self.library.hidden(section) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Library section is unavailable",
            ));
        }
        self.library.open(Some(section));
        Ok(dismissed | Dirty::Library.into())
    }

    /// Switches the open Library to another visible section.
    pub fn select_library_section(&mut self, section: LibrarySection) -> Changes {
        if !self.library.open || self.library.section == section || self.library.hidden(section) {
            return Changes::EMPTY;
        }
        self.library.open(Some(section));
        Dirty::Library.into()
    }

    /// Closes the Library after a user or browser request.
    pub fn dismiss_library(&mut self) -> Changes {
        self.close_library()
    }

    /// Applies the browser's visibility and loading flags for a section.
    pub fn set_library_section(
        &mut self,
        section: LibrarySection,
        flags: Flags<LibrarySectionFlag>,
    ) -> Changes {
        self.library.set_section(section, flags);
        Dirty::Library.into()
    }

    /// Inserts, updates or moves one browser item.
    pub fn upsert_library_item(
        &mut self,
        item: LibraryItem,
        before: Option<LibraryItemId>,
    ) -> Result<Changes> {
        self.library.upsert_item(item, before)?;
        Ok(Dirty::Library.into())
    }

    /// Removes one browser item.
    pub fn remove_library_item(&mut self, id: LibraryItemId) -> Result<Changes> {
        self.library.remove_item(id)?;
        Ok(Dirty::Library.into())
    }

    /// Shows or hides a section's rail tab for this window. At least one
    /// available section stays in the rail.
    pub fn set_library_rail_section(&mut self, section: LibrarySection, shown: bool) -> Changes {
        change(
            Dirty::Library,
            self.library.set_rail_section(section, shown),
        )
    }

    /// Updates the current section's search text.
    pub fn set_library_search(&mut self, query: &str) -> Changes {
        let section = self.library.section;
        let history = section == LibrarySection::History && self.library.capabilities.history;
        if query.len() > LIBRARY_TEXT_MAX_BYTES
            || !self.library.open
            || !(library_has_local_search(section) || history)
            || self.library.query(section) == query
        {
            return Changes::EMPTY;
        }
        self.library.set_query(section, query);
        if history {
            self.invalidate_library_history();
        }
        Dirty::Library.into()
    }

    /// Checks a row or section command against the current state. Destructive
    /// commands open a confirmation instead of reaching the browser.
    pub fn library_command(
        &mut self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
    ) -> (Changes, Option<LibraryRequest>) {
        let library = &self.library;
        if !library.open || library.section != section || self.library_history_busy(section) {
            return (Changes::EMPTY, None);
        }
        let request = LibraryRequest {
            section,
            item,
            command,
        };
        match command {
            LibraryCommand::Create => {
                if item.is_some()
                    || !matches!(section, LibrarySection::Routing | LibrarySection::Boosts)
                {
                    return (Changes::EMPTY, None);
                }
                let changes = if section == LibrarySection::Boosts {
                    self.close_library()
                } else {
                    Changes::EMPTY
                };
                (changes, Some(request))
            }
            LibraryCommand::Enable => {
                let eligible = section == LibrarySection::Media
                    && !library
                        .section_flags(section)
                        .has(LibrarySectionFlag::Enabled);
                (Changes::EMPTY, eligible.then_some(request))
            }
            LibraryCommand::Disable => {
                let eligible = section == LibrarySection::Media
                    && item.is_none()
                    && library
                        .section_flags(section)
                        .has(LibrarySectionFlag::Enabled);
                (Changes::EMPTY, eligible.then_some(request))
            }
            LibraryCommand::Remove
            | LibraryCommand::ForgetSite
            | LibraryCommand::ClearDownloads => (
                self.confirm_library_command(section, item, command)
                    .unwrap_or_default(),
                None,
            ),
            LibraryCommand::Open
            | LibraryCommand::Toggle
            | LibraryCommand::MoreFromSite
            | LibraryCommand::EditBoost
            | LibraryCommand::CopyBoost
            | LibraryCommand::OpenBackground
            | LibraryCommand::ShowInFolder
            | LibraryCommand::CopyFile => {
                let known = item
                    .and_then(|id| library.find_item(id))
                    .is_some_and(|value| value.section == section);
                let background = command == LibraryCommand::OpenBackground;
                let accepted = known
                    && (!background
                        || (section == LibrarySection::History && library.capabilities.history));
                if accepted && background {
                    self.library.background_opens = self.library.background_opens.saturating_add(1);
                }
                (Changes::EMPTY, accepted.then_some(request))
            }
        }
    }

    /// Whether a Boost switch would change the browser's current value.
    #[must_use]
    pub fn accepts_library_item_enabled(&self, item: LibraryItemId, enabled: bool) -> bool {
        self.library.open
            && self.library.section == LibrarySection::Boosts
            && self.library.find_item(item).is_some_and(|value| {
                value.section == LibrarySection::Boosts
                    && value.flags.has(LibraryItemFlag::Enabled) != enabled
            })
    }

    /// Opens Routing on a browser-supplied draft. The session closes Settings first.
    pub fn show_routing_editor(&mut self, mut draft: RoutingDraft) -> Result<MenuUpdate> {
        if self.onboarding.open
            || self.library.hidden(LibrarySection::Routing)
            || draft.pattern.len() > LIBRARY_TEXT_MAX_BYTES
            || draft
                .workspace
                .is_some_and(|space| self.workspaces.find(space).is_none())
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Routing editing is unavailable",
            ));
        }
        let changes = self.close_editors(AppearanceDismissalSource::Library)
            | self.close_address()
            | self.dismiss_preview();
        let closed = self.menus.retire();
        draft.serial = self
            .library
            .routing_editor
            .draft
            .serial
            .wrapping_add(1)
            .max(1);
        self.library.edit_route(draft);
        self.library.open(Some(LibrarySection::Routing));
        Ok(MenuUpdate {
            changes: changes | Dirty::Library.into(),
            closed,
            ..MenuUpdate::default()
        })
    }

    /// Whether a submission still belongs to the open draft.
    #[must_use]
    pub fn accepts_route(&self, value: &RoutingDraft) -> bool {
        let editor = &self.library.routing_editor;
        self.library.open
            && self.library.section == LibrarySection::Routing
            && editor.open
            && value.serial == editor.draft.serial
            && value.id == editor.draft.id
            && value.revision == editor.draft.revision
    }

    /// Whether the browser may be asked to save this route.
    #[must_use]
    pub fn valid_route(&self, value: &RoutingDraft) -> bool {
        !value.pattern.is_empty()
            && value.pattern.len() <= LIBRARY_TEXT_MAX_BYTES
            && value
                .workspace
                .is_none_or(|space| self.workspaces.find(space).is_some())
    }

    /// Closes the matching draft after a save, or keeps it open with an error.
    pub fn finish_route(&mut self, value: &RoutingDraft, saved: bool) -> Changes {
        if !self.accepts_route(value) {
            return Changes::EMPTY;
        }
        self.library.finish_route(saved);
        Dirty::Library.into()
    }

    /// Closes the routing form without saving.
    pub fn cancel_route(&mut self) -> Changes {
        let open = self.library.routing_editor.open;
        if open {
            self.library.finish_route(true);
        }
        change(Dirty::Library, open)
    }

    fn library_history_busy(&self, section: LibrarySection) -> bool {
        let history = &self.library.history;
        section == LibrarySection::History
            && self.library.capabilities.history
            && (history.query_pending || history.loading || history.failed)
    }

    pub(super) fn library_needs_confirmation(
        &self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
    ) -> bool {
        use crate::model::library_history::HistorySource;

        let library = &self.library;
        if !library.open || library.section != section || self.library_history_busy(section) {
            return false;
        }
        if command == LibraryCommand::ClearDownloads {
            return section == LibrarySection::Downloads
                && item.is_none()
                && library.capabilities.history;
        }
        let Some(value) = item
            .and_then(|id| library.find_item(id))
            .filter(|value| value.section == section)
        else {
            return false;
        };
        match command {
            LibraryCommand::ForgetSite => {
                section == LibrarySection::History
                    && library.history.source == HistorySource::History
                    && !value.site.is_empty()
            }
            LibraryCommand::Remove => matches!(
                section,
                LibrarySection::History | LibrarySection::Boosts | LibrarySection::Routing
            ),
            LibraryCommand::Open
            | LibraryCommand::Enable
            | LibraryCommand::Toggle
            | LibraryCommand::Create
            | LibraryCommand::MoreFromSite
            | LibraryCommand::ClearDownloads
            | LibraryCommand::EditBoost
            | LibraryCommand::CopyBoost
            | LibraryCommand::OpenBackground
            | LibraryCommand::Disable
            | LibraryCommand::ShowInFolder
            | LibraryCommand::CopyFile => false,
        }
    }
}

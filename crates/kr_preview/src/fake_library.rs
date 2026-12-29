//! Sample Library data for the preview. Names, sizes and sites are fixtures.

use std::{
    cell::{Cell, RefCell},
    time::SystemTime,
};

use gpui::App;
use kr_core::{
    core::{
        flags::Flags,
        ids::{DownloadId, LibraryItemId, SpaceId},
    },
    model::{
        downloads::{Download, DownloadCommand, DownloadFlag, DownloadState},
        library::{
            LibraryCommand, LibraryItem, LibraryItemFlag, LibrarySection, LibrarySectionFlag,
        },
        library_history::{DownloadFileGroup, HistorySort, HistorySource, LibraryCapabilities},
        routing::RoutingDraft,
    },
    state::store::{Changes, LibraryHistoryFlag, LibraryHistoryQuery, Store},
};

use crate::fake_browser::FakeBrowser;

/// History rows sent for each page.
const PAGE: usize = 12;
const HOUR_MS: i64 = 3_600_000;
const FIRST_ROUTE: u64 = 500;

#[derive(Clone)]
struct Visit {
    id: u64,
    title: &'static str,
    url: &'static str,
    site: &'static str,
    hours_ago: i64,
}

/// Mutable sample catalog behind the preview's Library.
pub(crate) struct FakeLibrary {
    now_ms: i64,
    history: RefCell<Vec<Visit>>,
    archive: RefCell<Vec<Visit>>,
    downloads: RefCell<Vec<Download>>,
    boosts: RefCell<Vec<(u64, &'static str, &'static str, bool)>>,
    routes: RefCell<Vec<RoutingDraft>>,
    media_enabled: Cell<bool>,
    query: RefCell<Option<LibraryHistoryQuery>>,
    shown: Cell<usize>,
    revision: Cell<u64>,
}

impl Default for FakeLibrary {
    fn default() -> Self {
        let now_ms = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
            });
        let pages = [
            (
                "Krypton — Fast, private browsing",
                "https://krypton.app/",
                "krypton.app",
            ),
            ("Example Domain", "https://example.com/", "example.com"),
            (
                "The Rust Programming Language",
                "https://doc.rust-lang.org/book/",
                "doc.rust-lang.org",
            ),
            (
                "Design tokens",
                "https://design.example/tokens",
                "design.example",
            ),
            (
                "Release notes",
                "https://www.example.org/releases/",
                "www.example.org",
            ),
        ];
        // Enough rows, over enough days, to page and to show every heading.
        let history = (0_u64..60)
            .zip(pages.into_iter().cycle())
            .map(|(row, (title, url, site))| Visit {
                id: 1000 + row,
                title,
                url,
                site,
                hours_ago: i64::try_from(row).unwrap_or(0) * 5,
            })
            .collect();
        let archive = vec![Visit {
            id: 1200,
            title: "Archived sample",
            url: "https://example.com/",
            site: "example.com",
            hours_ago: 1,
        }];
        Self {
            now_ms,
            history: RefCell::new(history),
            archive: RefCell::new(archive),
            downloads: RefCell::new(sample_downloads(now_ms)),
            boosts: RefCell::new(vec![
                (300, "Reading view", "example.com", true),
                (301, "Dark docs", "doc.rust-lang.org", false),
            ]),
            routes: RefCell::new(vec![RoutingDraft {
                id: FIRST_ROUTE,
                pattern: "design.example".to_owned(),
                workspace: SpaceId::from_raw(1),
                ..RoutingDraft::default()
            }]),
            media_enabled: Cell::new(false),
            query: RefCell::new(None),
            shown: Cell::new(0),
            revision: Cell::new(1),
        }
    }
}

fn sample_downloads(now_ms: i64) -> Vec<Download> {
    let exists = Flags::from(DownloadFlag::FileExists);
    let known = Flags::from(DownloadFlag::ProgressKnown);
    [
        (
            "Krypton-Setup.exe",
            "84.2 MB • krypton.app",
            DownloadState::Complete,
            exists,
            1.0,
            DownloadFileGroup::App,
        ),
        (
            "annual-report.pdf",
            "2.4 MB • example.com",
            DownloadState::Complete,
            exists,
            1.0,
            DownloadFileGroup::Document,
        ),
        (
            "aurora.jpg",
            "Canceled",
            DownloadState::Cancelled,
            Flags::EMPTY,
            0.0,
            DownloadFileGroup::Image,
        ),
        (
            "notes.zip",
            "Paused",
            DownloadState::Paused,
            known,
            0.7,
            DownloadFileGroup::Archive,
        ),
        (
            "dataset.zip",
            "12.6 of 30.0 MB • 3.2 MB/s",
            DownloadState::InProgress,
            known,
            0.42,
            DownloadFileGroup::Archive,
        ),
        (
            "stream.mp4",
            "4.1 MB",
            DownloadState::InProgress,
            Flags::EMPTY,
            0.0,
            DownloadFileGroup::Video,
        ),
    ]
    .into_iter()
    .zip(1_u64..)
    .filter_map(|((name, status, state, flags, progress, group), id)| {
        Some(Download {
            id: DownloadId::from_raw(id)?,
            state,
            flags,
            progress,
            file_name: name.to_owned(),
            status: status.to_owned(),
            icon: None,
            file_path: String::new(),
            file_group: group,
            time_ms: now_ms - i64::try_from(id).unwrap_or(0) * 20 * HOUR_MS,
            source_host: "example.com".to_owned(),
        })
    })
    .collect()
}

fn item(id: u64, section: LibrarySection, title: &str, subtitle: &str) -> Option<LibraryItem> {
    Some(LibraryItem {
        id: LibraryItemId::from_raw(id)?,
        section,
        flags: Flags::EMPTY,
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        group: String::new(),
        image: None,
        time_ms: 0,
        site: String::new(),
        folder_key: String::new(),
        folder_name: String::new(),
        file_path: String::new(),
        opener: String::new(),
    })
}

impl FakeLibrary {
    pub(crate) const fn capabilities() -> LibraryCapabilities {
        LibraryCapabilities {
            history: true,
            boosts: true,
            move_spaces: true,
            move_tabs: true,
            edit_spaces: true,
            edit_themes: true,
        }
    }

    /// Sends the downloads and makes every section available.
    pub(crate) fn seed(&self, store: &mut Store) -> Changes {
        let mut changes = store.set_library_section(LibrarySection::Routing, Flags::EMPTY);
        for download in self.downloads.borrow().iter() {
            if let Ok(next) = store.upsert_download(download.clone()) {
                changes |= next;
            }
        }
        changes
    }

    /// Replaces the rows of `section`.
    fn publish(&self, section: LibrarySection, store: &mut Store) -> Changes {
        let mut changes = Changes::EMPTY;
        let stale: Vec<LibraryItemId> = store
            .library()
            .items(section)
            .iter()
            .map(|item| item.id)
            .collect();
        for id in stale {
            if let Ok(next) = store.remove_library_item(id) {
                changes |= next;
            }
        }
        for item in self.items(section, store) {
            if let Ok(next) = store.upsert_library_item(item, None) {
                changes |= next;
            }
        }
        if section == LibrarySection::Media && self.media_enabled.get() {
            changes |= store.set_library_section(section, LibrarySectionFlag::Enabled.into());
        }
        changes
    }

    fn items(&self, section: LibrarySection, store: &Store) -> Vec<LibraryItem> {
        match section {
            LibrarySection::History => self.history_page(),
            LibrarySection::Boosts => self
                .boosts
                .borrow()
                .iter()
                .filter_map(|&(id, name, site, enabled)| {
                    let mut item = item(id, section, name, site)?;
                    item.flags.set(LibraryItemFlag::Enabled, enabled);
                    Some(item)
                })
                .collect(),
            LibrarySection::Routing => self
                .routes
                .borrow()
                .iter()
                .filter_map(|route| {
                    let space = route
                        .workspace
                        .and_then(|id| store.workspaces().find(id))
                        .map_or("Most recent workspace", |space| space.name.as_str());
                    let subtitle = format!("{} \u{2192} {space}", route.pattern);
                    item(route.id, section, &route.pattern, &subtitle)
                })
                .collect(),
            LibrarySection::Media if self.media_enabled.get() => (0_u64..24)
                .filter_map(|index| {
                    let folder = if index % 3 == 0 {
                        "Pictures"
                    } else {
                        "Downloads"
                    };
                    let mut item = item(400 + index, section, &format!("sample-{index}.png"), "")?;
                    item.flags.set(LibraryItemFlag::Video, index % 5 == 2);
                    folder.clone_into(&mut item.folder_key);
                    folder.clone_into(&mut item.folder_name);
                    Some(item)
                })
                .collect(),
            LibrarySection::Media | LibrarySection::Downloads | LibrarySection::Spaces => {
                Vec::new()
            }
        }
    }

    /// The rows of the current query, up to the pages asked for.
    fn history_page(&self) -> Vec<LibraryItem> {
        let query = self.query.borrow();
        let Some(query) = query.as_ref() else {
            return Vec::new();
        };
        self.matches(query)
            .into_iter()
            .take(self.shown.get())
            .filter_map(|visit| {
                let mut row = item(visit.id, LibrarySection::History, visit.title, visit.url)?;
                visit.site.clone_into(&mut row.site);
                row.time_ms = self.visited(&visit);
                if query.sort == HistorySort::Site {
                    visit.site.clone_into(&mut row.group);
                }
                Some(row)
            })
            .collect()
    }

    const fn visited(&self, visit: &Visit) -> i64 {
        self.now_ms - visit.hours_ago * HOUR_MS
    }

    fn matches(&self, query: &LibraryHistoryQuery) -> Vec<Visit> {
        let rows = match query.source {
            HistorySource::History => &self.history,
            HistorySource::Archive => &self.archive,
        };
        let text = query.text.to_lowercase();
        let mut rows: Vec<Visit> = rows
            .borrow()
            .iter()
            .filter(|visit| {
                (visit.title.to_lowercase().contains(&text) || visit.url.contains(&text))
                    && (query.site.is_empty() || visit.site == query.site)
                    && query.range.contains(self.visited(visit))
            })
            .cloned()
            .collect();
        if query.sort == HistorySort::Site {
            rows.sort_by_key(|visit| visit.site);
        }
        rows
    }

    fn publish_history(&self, store: &mut Store) -> Changes {
        let Some((generation, site, more)) = self.query.borrow().as_ref().map(|query| {
            (
                query.generation,
                query.site.clone(),
                self.matches(query).len() > self.shown.get(),
            )
        }) else {
            return Changes::EMPTY;
        };
        let mut changes = self.publish(LibrarySection::History, store);
        let flags = if more {
            LibraryHistoryFlag::HasMore.into()
        } else {
            Flags::EMPTY
        };
        changes |= store.set_library_history_state(generation, flags, &site);
        changes
    }

    fn remove(&self, section: LibrarySection, id: u64) {
        match section {
            LibrarySection::History => {
                self.history.borrow_mut().retain(|visit| visit.id != id);
                self.archive.borrow_mut().retain(|visit| visit.id != id);
            }
            LibrarySection::Boosts => self.boosts.borrow_mut().retain(|boost| boost.0 != id),
            LibrarySection::Routing => self.routes.borrow_mut().retain(|route| route.id != id),
            LibrarySection::Media | LibrarySection::Downloads | LibrarySection::Spaces => {}
        }
    }
}

/// Library callbacks, run by [`FakeBrowser`] in place of a real host.
impl FakeBrowser {
    fn update_library(
        &self,
        cx: &mut App,
        update: impl FnOnce(&FakeLibrary, &mut Store) -> Changes,
    ) {
        self.update_session(cx, |session, cx| {
            session.update_catalog_store(cx, |store| (update(&self.library, store), ()));
        });
    }

    pub(crate) fn library_shown(&self, section: LibrarySection, visible: bool, cx: &mut App) {
        // History is sent once its query arrives.
        if visible && section != LibrarySection::History {
            self.update_library(cx, |library, store| library.publish(section, store));
        }
    }

    pub(crate) fn run_library(
        &self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
        cx: &mut App,
    ) {
        let id = item.map_or(0, LibraryItemId::get);
        match command {
            LibraryCommand::Enable => self.library.media_enabled.set(true),
            LibraryCommand::Disable => self.library.media_enabled.set(false),
            LibraryCommand::Remove => self.library.remove(section, id),
            LibraryCommand::Toggle => self.library.toggle_boost(id, None),
            LibraryCommand::ClearDownloads => {
                self.clear_downloads(cx);
                return;
            }
            LibraryCommand::Create | LibraryCommand::Open if section == LibrarySection::Routing => {
                let mut draft = self
                    .library
                    .routes
                    .borrow()
                    .iter()
                    .find(|route| route.id == id)
                    .cloned()
                    .unwrap_or_default();
                draft.revision = self.library.revision.get();
                self.update_session(cx, |session, cx| {
                    if let Err(error) = session.show_routing_editor(draft, cx) {
                        log::warn!("preview: the route form can't open: {error}");
                    }
                });
                return;
            }
            LibraryCommand::Open
            | LibraryCommand::OpenBackground
            | LibraryCommand::Create
            | LibraryCommand::MoreFromSite
            | LibraryCommand::ForgetSite
            | LibraryCommand::EditBoost
            | LibraryCommand::CopyBoost
            | LibraryCommand::ShowInFolder
            | LibraryCommand::CopyFile => {
                log::info!("preview: Library {command:?} on {section:?} item {id}");
                return;
            }
        }
        if section == LibrarySection::History {
            self.update_library(cx, FakeLibrary::publish_history);
        } else {
            self.update_library(cx, |library, store| library.publish(section, store));
        }
    }

    pub(crate) fn query_library(&self, query: &LibraryHistoryQuery, cx: &mut App) {
        *self.library.query.borrow_mut() = Some(query.clone());
        self.library.shown.set(PAGE);
        self.update_library(cx, FakeLibrary::publish_history);
    }

    pub(crate) fn page_library(&self, generation: u64, cx: &mut App) -> bool {
        let current = self
            .library
            .query
            .borrow()
            .as_ref()
            .is_some_and(|query| query.generation == generation);
        if current {
            self.library.shown.set(self.library.shown.get() + PAGE);
            self.update_library(cx, FakeLibrary::publish_history);
        }
        current
    }

    pub(crate) fn switch_library_boost(&self, item: LibraryItemId, enabled: bool, cx: &mut App) {
        self.library.toggle_boost(item.get(), Some(enabled));
        self.update_library(cx, |library, store| {
            library.publish(LibrarySection::Boosts, store)
        });
    }

    pub(crate) fn save_library_route(&self, draft: &RoutingDraft, cx: &mut App) -> bool {
        let library = &self.library;
        if draft.revision != library.revision.get() || draft.pattern.contains(' ') {
            return false;
        }
        library.revision.set(draft.revision + 1);
        {
            let mut routes = library.routes.borrow_mut();
            if let Some(route) = routes.iter_mut().find(|route| route.id == draft.id) {
                route.clone_from(draft);
            } else {
                let next = routes
                    .iter()
                    .map(|route| route.id + 1)
                    .max()
                    .unwrap_or(FIRST_ROUTE);
                routes.push(RoutingDraft {
                    id: next,
                    ..draft.clone()
                });
            }
        }
        self.update_library(cx, |library, store| {
            library.publish(LibrarySection::Routing, store)
        });
        true
    }

    pub(crate) fn run_download(&self, id: DownloadId, command: DownloadCommand, cx: &mut App) {
        let changed = {
            let mut downloads = self.library.downloads.borrow_mut();
            let Some(place) = downloads.iter().position(|row| row.id == id) else {
                return;
            };
            match command {
                DownloadCommand::Remove => {
                    downloads.remove(place);
                    None
                }
                DownloadCommand::Cancel => downloads.get_mut(place).map(|row| {
                    row.state = DownloadState::Cancelled;
                    row.flags = Flags::EMPTY;
                    "Canceled".clone_into(&mut row.status);
                    row.clone()
                }),
                DownloadCommand::Open | DownloadCommand::ShowInFolder => {
                    log::info!("preview: download {command:?} on {}", id.get());
                    return;
                }
            }
        };
        self.update_library(cx, |_, store| {
            let result = if let Some(download) = changed {
                store.upsert_download(download)
            } else {
                store.remove_download(id)
            };
            result.unwrap_or_default()
        });
    }

    fn clear_downloads(&self, cx: &mut App) {
        let mut gone = Vec::new();
        self.library.downloads.borrow_mut().retain(|row| {
            let kept = row.pending();
            if !kept {
                gone.push(row.id);
            }
            kept
        });
        self.update_library(cx, |_, store| {
            let mut changes = Changes::EMPTY;
            for id in gone {
                changes |= store.remove_download(id).unwrap_or_default();
            }
            changes
        });
    }
}

impl FakeLibrary {
    /// Sets a Boost, or flips it without a value.
    fn toggle_boost(&self, id: u64, enabled: Option<bool>) {
        if let Some(boost) = self
            .boosts
            .borrow_mut()
            .iter_mut()
            .find(|boost| boost.0 == id)
        {
            boost.3 = enabled.unwrap_or(!boost.3);
        }
    }
}

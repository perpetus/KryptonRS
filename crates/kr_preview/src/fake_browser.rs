//! Standalone fake browser driving [`kr_shell::ShellSession`] in `kr_preview`.
//!
//! Owns simulated tabs, folders (including nested folders), split groups,
//! navigation history, workspaces, layout flags, and workspace gradient presets
//! so every chrome mode and drag interaction can be exercised interactively
//! without Chromium.

use std::{
    cell::{Cell, RefCell},
    num::{NonZeroU32, NonZeroU64},
    sync::Arc,
};

use gpui::{App, Context, Entity, WeakEntity};
use kr_core::{
    core::{
        color::Color,
        flags::Flags,
        geometry::{Point, Rect},
        ids::{
            DownloadId, FolderId, LibraryItemId, PrivacyFeatureId, ProfileId, SearchEngineId,
            SpaceId, SplitGroupId, TabId,
        },
        result::{Error, ErrorCode, Result as CoreResult},
    },
    layout::shell_layout::{
        frameless, next_sidebar_mode, sidebar_mode_of, with_browser_layout, with_sidebar_mode,
    },
    model::{
        appearance::AppearancePrefs,
        browser_settings::BrowserSetting,
        browser_tools::PermissionDecision,
        containers::{Container, ContainerCatalog, ContainerIcon},
        downloads::DownloadCommand,
        folder::{Folder, FolderCommand, FolderCommandKind, LiveFolderProvider},
        layout::{
            CompactMode, LayoutFlag, LayoutPrefs, PageMargins, SidebarToggle, TabLayout,
            ToolbarLayout,
        },
        library::{LibraryCommand, LibrarySection},
        library_history::LibraryCapabilities,
        look::InterfaceLook,
        menu::{MenuItem, MenuItemType, MenuKind, MenuTree},
        multi_page::split::{SplitLayout, make_split, reduce_split},
        navigation::{Disposition, NavCommand, NavState, SecurityLevel},
        privacy_features::PrivacyFeatureFlag,
        routing::RoutingDraft,
        settings::LayoutEdit,
        space::{ProfileChoice, Space, SpaceProfile, SpaceProfileStatus},
        suggestions::{Suggestion, SuggestionKind, SuggestionTextStyle},
        sync::SyncAction,
        tabs::{Tab, TabFlag},
        window::{Theme as CoreTheme, WindowCommand},
        workspace_editor::WorkspaceEditKind,
        workspace_theme::{ThemePoint, ThemeScheme, WorkspaceTheme},
    },
    presentation::settings::layout::edit_layout,
    state::store::{Changes, LibraryHistoryQuery, MenuRequest, Store},
};
use kr_shell::{Browser, MultiPageCapabilities, MultiPageCommand, ShellSession};
use kr_ui::{ActiveTheme as _, Appearance};

use crate::{
    fake_assistant::FakeAssistant,
    fake_folders,
    fake_library::FakeLibrary,
    fake_settings::{ASSISTANT_SWITCH, FakeSettings},
    fake_sync::FakeSync,
};

/// Workspace gradient presets available in the preview controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WorkspacePreset {
    #[default]
    Default,
    Plum,
    Ocean,
    SunsetTwoColor,
    AuroraThreeColor,
}

struct SeedTab {
    title: &'static str,
    url: &'static str,
    display: &'static str,
    security: SecurityLevel,
    page_color: Color,
    space_raw: u64,
    essential: bool,
    pinned: bool,
    folder_raw: Option<u64>,
    sleeping: bool,
}

const SEED_TABS: [SeedTab; 14] = [
    // Essentials (3 tiles shared across all Spaces)
    SeedTab {
        title: "Krypton Mail",
        url: "https://mail.krypton.local/inbox",
        display: "mail.krypton.local/inbox",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF1D_2A3A),
        space_raw: 1,
        essential: true,
        pinned: true,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Krypton Calendar",
        url: "https://calendar.krypton.local/week",
        display: "calendar.krypton.local/week",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF1F_2C24),
        space_raw: 1,
        essential: true,
        pinned: true,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Issue tracker",
        url: "https://issues.krypton.local/board/ui-port",
        display: "issues.krypton.local/board/ui-port",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF17_312C),
        space_raw: 1,
        essential: true,
        pinned: true,
        folder_raw: None,
        sleeping: false,
    },
    // Folder tabs in Space 1 (Docs -> root folder 1; Specs -> nested folder 2; Archive -> collapsed folder 3)
    SeedTab {
        title: "Architecture & Design Tokens",
        url: "https://docs.krypton.local/architecture/design-tokens",
        display: "docs.krypton.local/architecture/design-tokens",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF1E_293B),
        space_raw: 1,
        essential: false,
        pinned: true,
        folder_raw: Some(1),
        sleeping: false,
    },
    SeedTab {
        title: "Embed & Drag Specification",
        url: "https://docs.krypton.local/specs/embed-drag",
        display: "docs.krypton.local/specs/embed-drag",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF23_263A),
        space_raw: 1,
        essential: false,
        pinned: true,
        folder_raw: Some(2),
        sleeping: false,
    },
    SeedTab {
        title: "2025 Archived Notes",
        url: "https://docs.krypton.local/archive/2025",
        display: "docs.krypton.local/archive/2025",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF22_2226),
        space_raw: 1,
        essential: false,
        pinned: true,
        folder_raw: Some(3),
        sleeping: true,
    },
    // Pinned tabs outside folders in Space 1
    SeedTab {
        title: "Release notes — December 2026",
        url: "https://krypton.local/releases/2026-12",
        display: "krypton.local/releases/2026-12",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF2B_1D38),
        space_raw: 1,
        essential: false,
        pinned: true,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Local diagnostics",
        url: "http://localhost:8080/metrics",
        display: "localhost:8080/metrics",
        security: SecurityLevel::Info,
        page_color: Color(0xFF33_2718),
        space_raw: 1,
        essential: false,
        pinned: true,
        folder_raw: None,
        sleeping: false,
    },
    // Today (regular) tabs in Space 1 — tabs 9 & 10 are paired in a SplitGroup
    SeedTab {
        title: "Start page",
        url: "",
        display: "",
        security: SecurityLevel::None,
        page_color: Color(0xFF1B_1B1E),
        space_raw: 1,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Split Pane A — Layout Reference",
        url: "https://krypton.local/split/left",
        display: "krypton.local/split/left",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF1E_293B),
        space_raw: 1,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Split Pane B — Live Inspector",
        url: "https://krypton.local/split/right",
        display: "krypton.local/split/right",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF26_2238),
        space_raw: 1,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: false,
    },
    SeedTab {
        title: "Typography & Ellipsis specimen — supercalifragilisticexpialidocious",
        url: "https://specimens.krypton.local/unicode/combining-and-emoji/long-path",
        display: "specimens.krypton.local/unicode/combining-and-emoji/long-path",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF1E_2230),
        space_raw: 1,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: true,
    },
    // Space 2 ("Work") tabs
    SeedTab {
        title: "Work — Sprint Dashboard",
        url: "https://work.krypton.local/sprint",
        display: "work.krypton.local/sprint",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF17_283B),
        space_raw: 2,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: false,
    },
    // Space 3 ("Research") tabs
    SeedTab {
        title: "Research — GPUI Performance Notes",
        url: "https://research.krypton.local/gpui-perf",
        display: "research.krypton.local/gpui-perf",
        security: SecurityLevel::Secure,
        page_color: Color(0xFF24_1C3A),
        space_raw: 3,
        essential: false,
        pinned: false,
        folder_raw: None,
        sleeping: false,
    },
];

const NEW_TAB_TITLE: &str = "New tab";

#[derive(Clone)]
struct TabRecord {
    id: TabId,
    url: String,
    display: String,
    security: SecurityLevel,
    history_index: usize,
    history_len: usize,
}

/// Stands in for Krypton: owns tab history, spaces, folders, splits, and
/// layout preferences, echoing authoritative updates back into [`ShellSession`].
pub(crate) struct FakeBrowser {
    session: RefCell<Option<WeakEntity<ShellSession>>>,
    tabs: RefCell<Vec<TabRecord>>,
    active: Cell<Option<TabId>>,
    next_id: Cell<u64>,
    next_split_id: Cell<u64>,
    spaces: RefCell<Vec<Space>>,
    active_space: Cell<Option<SpaceId>>,
    prefs: Cell<LayoutPrefs>,
    preset: Cell<WorkspacePreset>,
    active_menu: Cell<Option<(NonZeroU32, MenuKind, u64)>>,
    pub(crate) library: FakeLibrary,
    settings: FakeSettings,
    sync: FakeSync,
    pub(crate) assistant: FakeAssistant,
}

impl Default for FakeBrowser {
    fn default() -> Self {
        let personal = SpaceId::from_raw(1);
        let work = SpaceId::from_raw(2);
        let research = SpaceId::from_raw(3);
        let design = SpaceId::from_raw(4);
        let dev = SpaceId::from_raw(5);
        let spaces = vec![
            Space {
                id: personal,
                name: "Personal".to_owned(),
                glyph: String::new(),
                color: Color(0x0000_0000),
            },
            Space {
                id: work,
                name: "Work".to_owned(),
                glyph: "\u{1F4BC}".to_owned(),
                color: Color(0xFF3B_82F6),
            },
            Space {
                id: research,
                name: "Research".to_owned(),
                glyph: "\u{2728}".to_owned(),
                color: Color(0xFF7C_5CFF),
            },
            Space {
                id: design,
                name: "Design".to_owned(),
                glyph: "\u{1F3A8}".to_owned(),
                color: Color(0xFFEC_4899),
            },
            Space {
                id: dev,
                name: "Dev".to_owned(),
                glyph: "\u{26A1}".to_owned(),
                color: Color(0xFF14_B8A6),
            },
        ];
        let mut prefs = LayoutPrefs::default();
        prefs.flags.set(LayoutFlag::WorkspaceSwipe, true);
        Self {
            session: RefCell::new(None),
            tabs: RefCell::new(Vec::new()),
            active: Cell::new(None),
            next_id: Cell::new(0),
            next_split_id: Cell::new(1),
            spaces: RefCell::new(spaces),
            active_space: Cell::new(personal),
            prefs: Cell::new(prefs),
            preset: Cell::new(WorkspacePreset::Default),
            active_menu: Cell::new(None),
            library: FakeLibrary::default(),
            settings: FakeSettings::default(),
            sync: FakeSync::default(),
            assistant: FakeAssistant::default(),
        }
    }
}

impl FakeBrowser {
    /// Connects the session and seeds initial spaces, folders (including a
    /// nested folder), tabs, split group, and nav state.
    pub(crate) fn attach(&self, session: &Entity<ShellSession>, cx: &mut App) {
        *self.session.borrow_mut() = Some(session.downgrade());
        let spaces = self.spaces.borrow().clone();
        let active_space = self.active_space.get();
        let prefs = self.prefs.get();
        let ws_theme = workspace_theme_for_preset(self.preset.get());
        let theme = CoreTheme {
            dark: matches!(cx.theme().appearance, Appearance::Dark),
            incognito: false,
            high_contrast: cx.theme().system.high_contrast,
            accent: Color(0),
        };

        let seed_folders = if let (Some(f1), Some(f2), Some(f3)) = (
            FolderId::from_raw(1),
            FolderId::from_raw(2),
            FolderId::from_raw(3),
        ) {
            vec![
                Folder {
                    id: f1,
                    space: SpaceId::from_raw(1),
                    parent: None,
                    name: "Docs".to_owned(),
                    glyph: String::new(),
                    order: 0,
                    tab_slot: 0,
                    collapsed: false,
                    live_kind: LiveFolderProvider::Off,
                    live_source: String::new(),
                    live_interval_minutes: 30,
                    live_max_items: 20,
                    live_status: String::new(),
                    live_supported: false,
                },
                Folder {
                    id: f2,
                    space: SpaceId::from_raw(1),
                    parent: Some(f1),
                    name: "Specs".to_owned(),
                    glyph: String::new(),
                    order: 0,
                    tab_slot: 0,
                    collapsed: false,
                    live_kind: LiveFolderProvider::Off,
                    live_source: String::new(),
                    live_interval_minutes: 30,
                    live_max_items: 20,
                    live_status: String::new(),
                    live_supported: false,
                },
                Folder {
                    id: f3,
                    space: SpaceId::from_raw(1),
                    parent: None,
                    name: "Archive".to_owned(),
                    glyph: String::new(),
                    order: 1,
                    tab_slot: 0,
                    collapsed: true,
                    live_kind: LiveFolderProvider::Off,
                    live_source: String::new(),
                    live_interval_minutes: 30,
                    live_max_items: 20,
                    live_status: String::new(),
                    live_supported: false,
                },
            ]
        } else {
            Vec::new()
        };

        self.update_session(cx, |s, cx| {
            let _ = s.set_theme(theme, cx);
            let _ = s.set_layout_prefs(prefs, cx);
            let _ = s.set_spaces(spaces.clone(), active_space, cx);
            if let Some(p1) = ProfileId::from_raw(1) {
                let profiles: Vec<SpaceProfile> = spaces
                    .iter()
                    .filter_map(|sp| {
                        sp.id.map(|id| SpaceProfile {
                            space: id,
                            profile: Some(p1),
                            status: SpaceProfileStatus::Ready,
                            in_use: id == SpaceId::from_raw(1).unwrap_or(id),
                        })
                    })
                    .collect();
                let choices = vec![ProfileChoice {
                    id: p1,
                    name: "Default Profile".to_owned(),
                    current: true,
                }];
                let _ = s.set_space_profiles(choices, profiles, cx);
                if let Err(err) = s.set_container_catalog(
                    p1,
                    ContainerCatalog {
                        available: true,
                        entries: vec![
                            Container {
                                id: "personal".to_owned(),
                                name: "Personal".to_owned(),
                                icon: ContainerIcon::Personal,
                                color: Color(0xFF37_ADFF),
                            },
                            Container {
                                id: "work".to_owned(),
                                name: "Work".to_owned(),
                                icon: ContainerIcon::Work,
                                color: Color(0xFF00_C79A),
                            },
                        ],
                    },
                    cx,
                ) {
                    log::warn!("fake_browser: failed to seed container catalog: {err:?}");
                }
            }
            drop(s.set_workspace_theme(active_space, ws_theme, cx));
            drop(s.set_folders(seed_folders, cx));
            s.update_catalog_store(cx, |store| (self.library.seed(store), ()));
        });
        self.update_settings(cx, FakeSettings::seed);

        let mut split_a = None;
        let mut split_b = None;
        let mut initial_active = None;
        for (i, seed) in SEED_TABS.iter().enumerate() {
            if let Some(id) = self.open_seed(seed, cx) {
                if i == 3 {
                    initial_active = Some(id);
                } else if i == 9 {
                    split_a = Some(id);
                } else if i == 10 {
                    split_b = Some(id);
                }
            }
        }

        if let (Some(a), Some(b), Some(split_id)) = (split_a, split_b, SplitGroupId::from_raw(1))
            && let Ok(group) = make_split(
                split_id,
                SpaceId::from_raw(1),
                &[a, b],
                a,
                SplitLayout::Columns,
            )
        {
            self.update_session_fallible(cx, |s, cx| s.upsert_split_group(group, cx));
        }

        if let Some(id) = initial_active {
            self.activate_tab(id, cx);
        }
        self.update_session(cx, |session, cx| {
            session.update_store(cx, |store| (self.assistant.seed(store), ()));
        });
    }

    pub(crate) fn open_new_tab(&self, cx: &mut App) {
        Browser::new_tab(self, cx);
    }

    /// The tab that a chat fills: the shown one if it's a new tab, and with
    /// `make` another one otherwise.
    pub(crate) fn chat_tab(&self, make: bool, cx: &mut App) -> Option<TabId> {
        let active = self.active.get().filter(|active| {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .any(|tab| tab.id == *active && tab.url.is_empty())
        });
        if active.is_some() || !make {
            return active;
        }
        self.open_start_page(cx)
    }

    fn open_start_page(&self, cx: &mut App) -> Option<TabId> {
        let space_raw = self.active_space.get().map_or(1, SpaceId::get);
        let seed = SeedTab {
            title: NEW_TAB_TITLE,
            url: "",
            display: "",
            security: SecurityLevel::None,
            page_color: Color(0xFF1B_1B1E),
            space_raw,
            essential: false,
            pinned: false,
            folder_raw: None,
            sleeping: false,
        };
        let id = self.open_seed(&seed, cx)?;
        self.activate_tab(id, cx);
        Some(id)
    }

    pub(crate) fn session(&self) -> Option<WeakEntity<ShellSession>> {
        self.session.borrow().clone()
    }

    #[must_use]
    pub(crate) fn layout_prefs(&self) -> LayoutPrefs {
        self.prefs.get()
    }

    #[must_use]
    pub(crate) fn workspace_preset(&self) -> WorkspacePreset {
        self.preset.get()
    }

    /// Switches to a vertical chrome layout (`Multiple`, `Single`, `Collapsed`).
    pub(crate) fn set_vertical_layout(&self, layout: ToolbarLayout, cx: &mut App) {
        let mut prefs = self.prefs.get();
        prefs.flags.set(LayoutFlag::TabsClassic, false);
        prefs.flags.set(LayoutFlag::TabsCompact, false);
        prefs.flags.set(LayoutFlag::TabsDynamic, false);
        prefs.flags = with_browser_layout(prefs.flags, layout);
        self.apply_prefs(prefs, cx);
    }

    /// Switches to a horizontal tab layout (`Classic`, `Compact`, `Dynamic`).
    pub(crate) fn set_tab_layout(&self, layout: TabLayout, cx: &mut App) {
        let mut prefs = self.prefs.get();
        prefs
            .flags
            .set(LayoutFlag::TabsClassic, layout == TabLayout::Classic);
        prefs
            .flags
            .set(LayoutFlag::TabsCompact, layout == TabLayout::Compact);
        prefs
            .flags
            .set(LayoutFlag::TabsDynamic, layout == TabLayout::Dynamic);
        self.apply_prefs(prefs, cx);
    }

    /// Applies a typed settings layout edit (pairing Frameless/Compact, pins,
    /// margins, and narrow rail cleanly).
    pub(crate) fn edit_layout(&self, edit: LayoutEdit, cx: &mut App) {
        self.apply_prefs(edit_layout(self.prefs.get(), edit), cx);
    }

    /// Switches compact mode target (`Off`, `HideSidebar`, `HideToolbar`, `HideBoth`)
    /// while pairing `FramelessMode` (`frameless-appearance.md:38-40`).
    pub(crate) fn set_compact_mode(&self, mode: CompactMode, cx: &mut App) {
        let mut prefs = self.prefs.get();
        let active = mode != CompactMode::Off;
        prefs.flags.set(LayoutFlag::CompactMode, active);
        prefs.flags.set(LayoutFlag::FramelessMode, active);
        prefs.flags.set(LayoutFlag::CompactTargetsExplicit, active);
        prefs.flags.set(
            LayoutFlag::CompactHideSidebar,
            matches!(mode, CompactMode::HideSidebar | CompactMode::HideBoth),
        );
        prefs.flags.set(
            LayoutFlag::CompactHideToolbar,
            matches!(mode, CompactMode::HideToolbar | CompactMode::HideBoth),
        );
        self.apply_prefs(prefs, cx);
    }

    /// Toggles an independent layout flag (`SidebarRight`, `CenteredAddress`,
    /// `SeamlessToolbar`, `SquareFrame`, `WorkspaceSwipe`, etc.).
    pub(crate) fn toggle_flag(&self, flag: LayoutFlag, cx: &mut App) {
        let mut prefs = self.prefs.get();
        let next = !prefs.flags.has(flag);
        prefs.flags.set(flag, next);
        self.apply_prefs(prefs, cx);
    }

    /// Turns on every flag in `flags`.
    pub(crate) fn add_layout(&self, flags: Flags<LayoutFlag>, cx: &mut App) {
        let mut prefs = self.prefs.get();
        prefs.flags |= flags;
        self.apply_prefs(prefs, cx);
    }

    /// Switches page margin density (`Minimal`, `Compact`, `Standard`).
    pub(crate) fn set_margins(&self, margins: PageMargins, cx: &mut App) {
        let mut prefs = self.prefs.get();
        prefs.flags.set(LayoutFlag::SquareFrame, false);
        self.apply_prefs(edit_layout(prefs, LayoutEdit::PageMargins(margins)), cx);
    }

    /// Applies one of the preview workspace gradient presets.
    pub(crate) fn set_workspace_preset(&self, preset: WorkspacePreset, cx: &mut App) {
        self.preset.set(preset);
        let active_space = self.active_space.get();
        let ws_theme = workspace_theme_for_preset(preset);
        self.update_session(cx, |s, cx| {
            drop(s.set_workspace_theme(active_space, ws_theme, cx));
        });
    }

    fn update_settings(
        &self,
        cx: &mut App,
        update: impl FnOnce(&FakeSettings, &mut Store) -> CoreResult<Changes>,
    ) {
        self.update_session_fallible(cx, |session, cx| {
            session.update_store(cx, |store| match update(&self.settings, store) {
                Ok(changes) => (changes, Ok(changes)),
                Err(error) => (Changes::EMPTY, Err(error)),
            })
        });
    }

    fn publish_sync(&self, cx: &mut App) {
        let state = self.sync.state();
        self.update_session(cx, |session, cx| {
            session.update_store(cx, |store| (store.set_sync_state(state), ()));
        });
    }

    fn apply_prefs(&self, prefs: LayoutPrefs, cx: &mut App) {
        self.prefs.set(prefs);
        self.update_session(cx, |s, cx| {
            let _ = s.set_layout_prefs(prefs, cx);
        });
    }

    fn open_seed(&self, seed: &SeedTab, cx: &mut App) -> Option<TabId> {
        let raw = self.next_id.get().checked_add(1)?;
        self.next_id.set(raw);
        let id = TabId::from_raw(raw)?;
        let title: Arc<str> = Arc::from(seed.title);
        let index = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.push(TabRecord {
                id,
                url: seed.url.to_owned(),
                display: seed.display.to_owned(),
                security: seed.security,
                history_index: usize::from(!seed.url.is_empty()),
                history_len: if seed.url.is_empty() { 1 } else { 2 },
            });
            tabs.len().saturating_sub(1)
        };
        let mut flags = Flags::EMPTY;
        flags.set(TabFlag::Favorite, seed.essential);
        flags.set(TabFlag::Pinned, seed.pinned || seed.essential);
        flags.set(TabFlag::Sleeping, seed.sleeping);
        flags.set(TabFlag::StartPage, seed.url.is_empty());
        let tab = Tab {
            id,
            space: SpaceId::from_raw(seed.space_raw),
            flags,
            title,
            url: seed.url.to_owned(),
            favicon: None,
            folder: seed.folder_raw.and_then(FolderId::from_raw),
            page_color: Color(0),
        };
        // Ordering rule (`docs/embed-design.md:252`): insert at the host index
        // first, then publish separately sampled page colour and activation.
        self.update_session_fallible(cx, |s, cx| {
            let _ = s.insert_tab(index, tab, cx)?;
            s.set_tab_page_color(id, seed.page_color, cx)
        });
        Some(id)
    }

    fn sync_nav_for_active(&self, cx: &mut App) {
        let active = self.active.get();
        let nav = {
            let tabs = self.tabs.borrow();
            if let Some(rec) = active.and_then(|id| tabs.iter().find(|t| t.id == id)) {
                NavState {
                    can_go_back: rec.history_index > 0,
                    can_go_forward: rec.history_index + 1 < rec.history_len,
                    is_loading: false,
                    security: rec.security,
                    display_text: rec.display.clone(),
                    full_url: rec.url.clone(),
                }
            } else {
                NavState::default()
            }
        };
        self.update_session(cx, |s, cx| {
            let _ = s.set_nav_state(nav, cx);
        });
    }

    pub(crate) fn update_session(
        &self,
        cx: &mut App,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>),
    ) {
        let Some(session) = self.session.borrow().as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        session.update(cx, update);
    }

    fn update_session_fallible(
        &self,
        cx: &mut App,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) -> CoreResult<Changes>,
    ) {
        let Some(session) = self.session.borrow().as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        if let Err(error) = session.update(cx, update) {
            log::error!("preview: fake browser and shell disagree: {error}");
        }
    }
}

impl Browser for FakeBrowser {
    fn supports_content_radii(&self) -> bool {
        true
    }

    fn activate_tab(&self, tab: TabId, cx: &mut App) {
        self.active.set(Some(tab));
        self.update_session_fallible(cx, |s, cx| s.set_active_tab(Some(tab), cx));
        self.sync_nav_for_active(cx);
    }

    fn close_tab(&self, tab: TabId, cx: &mut App) {
        let neighbour = {
            let mut tabs = self.tabs.borrow_mut();
            let Some(index) = tabs.iter().position(|t| t.id == tab) else {
                return;
            };
            tabs.remove(index);
            tabs.get(index)
                .or_else(|| index.checked_sub(1).and_then(|before| tabs.get(before)))
                .map(|t| t.id)
        };
        // A closed folder tab leaves the subfolders below it in place.
        let session = self.session.borrow().as_ref().and_then(WeakEntity::upgrade);
        let folder_before = session.as_ref().and_then(|session| {
            let store = session.read(cx).store();
            let folder = store.tabs().find(tab)?.folder?;
            Some((folder, fake_folders::own_tabs(store, folder)))
        });
        self.update_session_fallible(cx, |s, cx| s.remove_tab(tab, cx));
        if let (Some(session), Some((folder, before))) = (session, folder_before)
            && let Err(error) = fake_folders::reanchor(&session, folder, &before, cx)
        {
            log::error!("preview: folder order after closing a tab failed: {error}");
        }
        if self.active.get() == Some(tab) {
            self.active.set(None);
            if let Some(neighbour) = neighbour {
                self.activate_tab(neighbour, cx);
            } else {
                self.update_session_fallible(cx, |s, cx| s.set_active_tab(None, cx));
                self.sync_nav_for_active(cx);
            }
        }
    }

    fn new_tab(&self, cx: &mut App) {
        if self.open_start_page(cx).is_some() {
            self.update_session(cx, |session, cx| session.focus_address(false, cx));
        }
    }

    fn move_tab(&self, tab: TabId, space: Option<SpaceId>, to_index: usize, cx: &mut App) {
        let session_weak = self.session.borrow().clone();
        // Deferred echo mirroring `browser_adapter.cc:2989-2995`.
        cx.defer(move |cx| {
            let Some(session) = session_weak.as_ref().and_then(WeakEntity::upgrade) else {
                return;
            };
            session.update(cx, |s, cx| {
                if let Some(mut existing) = s.store().tabs().find(tab).cloned()
                    && space.is_some()
                    && existing.space != space
                {
                    existing.space = space;
                    drop(s.update_tab(existing, cx));
                }
                let max_idx = s.store().tabs().tabs().len().saturating_sub(1);
                let clamped = to_index.min(max_idx);
                if let Err(err) = s.move_tab(tab, clamped, cx) {
                    log::warn!("preview: move_tab failed: {err}");
                }
            });
        });
    }

    fn set_tab_flags(
        &self,
        tab: TabId,
        mask: Flags<TabFlag>,
        values: Flags<TabFlag>,
        cx: &mut App,
    ) {
        let session_weak = self.session.borrow().clone();
        // Deferred echo mirroring `browser_adapter.cc:2996-3001` so
        // `finish_tab_drop` sees the pre-echo Essential promotion just as in
        // Krypton (`shell.cpp:498-519`).
        cx.defer(move |cx| {
            let Some(session) = session_weak.as_ref().and_then(WeakEntity::upgrade) else {
                return;
            };
            session.update(cx, |s, cx| {
                let Some(mut existing) = s.store().tabs().find(tab).cloned() else {
                    return;
                };
                let next_bits =
                    (existing.flags.bits() & !mask.bits()) | (values.bits() & mask.bits());
                existing.flags = Flags::from_bits(next_bits);
                if existing.flags.has(TabFlag::Favorite) || !existing.flags.has(TabFlag::Pinned) {
                    existing.folder = None;
                }
                if let Err(err) = s.update_tab(existing, cx) {
                    log::warn!("preview: set_tab_flags failed: {err}");
                }
            });
        });
    }

    fn navigate(&self, text: &str, disposition: Disposition, cx: &mut App) {
        log::info!("preview: navigate url={text} disposition={disposition:?}");
        if disposition == Disposition::NewTab {
            let space_raw = self.active_space.get().map_or(1, SpaceId::get);
            let raw = self.next_id.get().saturating_add(1);
            self.next_id.set(raw);
            let Some(id) = TabId::from_raw(raw) else {
                return;
            };
            let index = {
                let mut tabs = self.tabs.borrow_mut();
                tabs.push(TabRecord {
                    id,
                    url: text.to_owned(),
                    display: text.to_owned(),
                    security: SecurityLevel::Secure,
                    history_index: 1,
                    history_len: 2,
                });
                tabs.len().saturating_sub(1)
            };
            let tab = Tab {
                id,
                space: SpaceId::from_raw(space_raw),
                flags: Flags::EMPTY,
                title: Arc::from(text),
                url: text.to_owned(),
                favicon: None,
                folder: None,
                page_color: Color(0),
            };
            self.update_session_fallible(cx, |s, cx| s.insert_tab(index, tab, cx));
            self.activate_tab(id, cx);
        } else if let Some(active) = self.active.get() {
            {
                let mut tabs = self.tabs.borrow_mut();
                if let Some(rec) = tabs.iter_mut().find(|t| t.id == active) {
                    text.clone_into(&mut rec.url);
                    text.clone_into(&mut rec.display);
                    rec.security = if text.starts_with("https://") {
                        SecurityLevel::Secure
                    } else if text.starts_with("http://") {
                        SecurityLevel::Warning
                    } else {
                        SecurityLevel::None
                    };
                }
            }
            self.update_session_fallible(cx, |session, cx| {
                let Some(mut tab) = session.store().tabs().find(active).cloned() else {
                    return Ok(Changes::EMPTY);
                };
                tab.flags.set(TabFlag::StartPage, false);
                tab.title = Arc::from(text);
                text.clone_into(&mut tab.url);
                session.update_tab(tab, cx)
            });
            self.sync_nav_for_active(cx);
        }
    }

    fn nav_command(&self, command: NavCommand, cx: &mut App) {
        let Some(active) = self.active.get() else {
            return;
        };
        {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(rec) = tabs.iter_mut().find(|t| t.id == active) {
                match command {
                    NavCommand::Back if rec.history_index > 0 => rec.history_index -= 1,
                    NavCommand::Forward if rec.history_index + 1 < rec.history_len => {
                        rec.history_index += 1;
                    }
                    NavCommand::Back
                    | NavCommand::Forward
                    | NavCommand::Reload
                    | NavCommand::Stop
                    | NavCommand::Home => {}
                }
            }
        }
        self.sync_nav_for_active(cx);
    }

    fn resize_sidebar(&self, width: f32, cx: &mut App) {
        let session_weak = self.session.borrow().clone();
        let Some(session) = session_weak.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        let Some(next) = session.read(cx).store().sidebar_resize_prefs(width) else {
            return;
        };
        self.apply_prefs(next, cx);
    }

    fn toggle_sidebar(&self, toggle: SidebarToggle, cx: &mut App) {
        let mut prefs = self.prefs.get();
        match toggle {
            SidebarToggle::Compact => {
                let next = !frameless(prefs.flags);
                prefs = edit_layout(prefs, LayoutEdit::CompactMode(next));
            }
            SidebarToggle::Collapse | SidebarToggle::Cycle => {
                let current = sidebar_mode_of(prefs.flags);
                let next = next_sidebar_mode(current, toggle);
                prefs.flags = with_sidebar_mode(prefs.flags, next);
            }
        }
        self.apply_prefs(prefs, cx);
    }

    fn select_space(&self, space: SpaceId, cx: &mut App) {
        self.active_space.set(Some(space));
        let preset = match space.get() {
            2 => WorkspacePreset::Ocean,
            3 => WorkspacePreset::AuroraThreeColor,
            4 => WorkspacePreset::SunsetTwoColor,
            5 => WorkspacePreset::Plum,
            _ => WorkspacePreset::Default,
        };
        self.preset.set(preset);
        let ws_theme = workspace_theme_for_preset(preset);
        self.update_session(cx, |s, cx| {
            let _ = s.set_active_space(Some(space), cx);
            drop(s.set_workspace_theme(Some(space), ws_theme, cx));
        });
    }

    fn move_space(&self, space: SpaceId, to_index: usize, cx: &mut App) -> CoreResult {
        let mut spaces = self.spaces.borrow_mut();
        let Some(from) = spaces.iter().position(|s| s.id == Some(space)) else {
            return Err(Error::new(ErrorCode::NotFound, "unknown space"));
        };
        let item = spaces.remove(from);
        let target = to_index.min(spaces.len());
        spaces.insert(target, item);
        let next = spaces.clone();
        drop(spaces);
        let active = self.active_space.get();
        self.update_session(cx, |s, cx| {
            let _ = s.set_spaces(next, active, cx);
        });
        Ok(())
    }

    fn move_space_tab(
        &self,
        tab: TabId,
        space: SpaceId,
        to_index: usize,
        cx: &mut App,
    ) -> CoreResult {
        self.move_tab(tab, Some(space), to_index, cx);
        Ok(())
    }

    fn can_folders(&self) -> bool {
        true
    }

    fn folder_command(&self, command: &FolderCommand<'_>, cx: &mut App) -> CoreResult {
        let Some(session) = self.session.borrow().as_ref().and_then(WeakEntity::upgrade) else {
            return Err(Error::new(ErrorCode::NotFound, "no session"));
        };
        match command.kind {
            FolderCommandKind::Collapse => {
                let id = command
                    .folder
                    .ok_or_else(|| Error::new(ErrorCode::InvalidArgument, "missing folder"))?;
                let mut folder = session
                    .read(cx)
                    .store()
                    .folders()
                    .find(id)
                    .cloned()
                    .ok_or_else(|| Error::new(ErrorCode::NotFound, "unknown folder"))?;
                folder.collapsed = command.collapsed;
                session.update(cx, |s, cx| s.upsert_folder(folder, cx))?;
                Ok(())
            }
            FolderCommandKind::MoveTab => {
                let tab_id = command
                    .tab
                    .ok_or_else(|| Error::new(ErrorCode::InvalidArgument, "missing tab"))?;
                fake_folders::move_tab(&session, tab_id, command.folder, command.child_index, cx)
            }
            FolderCommandKind::Move => {
                let id = command
                    .folder
                    .ok_or_else(|| Error::new(ErrorCode::InvalidArgument, "missing folder"))?;
                fake_folders::move_folder(
                    &session,
                    id,
                    command.parent,
                    command.index,
                    command.child_index,
                    cx,
                )
            }
            FolderCommandKind::Create
            | FolderCommandKind::Rename
            | FolderCommandKind::Unpack
            | FolderCommandKind::Delete
            | FolderCommandKind::NewTab
            | FolderCommandKind::SetLive
            | FolderCommandKind::RefreshLive
            | FolderCommandKind::RestoreLiveItems => Ok(()),
        }
    }

    fn multi_page_capabilities(&self) -> MultiPageCapabilities {
        MultiPageCapabilities {
            splits: true,
            glance: false,
            snap_layouts: false,
        }
    }

    fn multi_page_command(&self, command: &MultiPageCommand, cx: &mut App) -> CoreResult {
        let Some(session) = self.session.borrow().as_ref().and_then(WeakEntity::upgrade) else {
            return Err(Error::new(ErrorCode::NotFound, "no session"));
        };
        match command {
            MultiPageCommand::NewSplit {
                tab,
                members,
                layout,
            } => {
                let list: Vec<TabId> = members.iter().flatten().copied().collect();
                let next_raw = self.next_split_id.get().saturating_add(1);
                self.next_split_id.set(next_raw);
                let id = SplitGroupId::from_raw(next_raw)
                    .ok_or_else(|| Error::new(ErrorCode::InvalidArgument, "split id overflow"))?;
                let space = self.active_space.get();
                let group = make_split(id, space, &list, *tab, *layout)
                    .map_err(|_| Error::new(ErrorCode::InvalidArgument, "invalid split"))?;
                session.update(cx, |s, cx| {
                    let old_groups: Vec<(SplitGroupId, u64)> = list
                        .iter()
                        .filter_map(|&m| s.store().multi_page().split_for_tab(m))
                        .map(|g| (g.id, g.revision))
                        .collect();
                    for (old_id, rev) in old_groups {
                        drop(s.remove_split_group(old_id, rev, cx));
                    }
                    s.upsert_split_group(group, cx)
                })?;
                Ok(())
            }
            MultiPageCommand::EditSplit {
                group,
                revision,
                edit,
                ..
            } => {
                let existing = {
                    let s = session.read(cx);
                    let store = s.store();
                    let mp = store.multi_page();
                    store
                        .tabs()
                        .tabs()
                        .iter()
                        .filter_map(|t| mp.split_for_tab(t.id))
                        .find(|g| g.id == *group)
                        .copied()
                        .ok_or_else(|| Error::new(ErrorCode::NotFound, "unknown split group"))?
                };
                let reduced = reduce_split(&existing, *revision, *edit)
                    .map_err(|_| Error::new(ErrorCode::InvalidArgument, "split edit rejected"))?;
                match reduced {
                    Some(next) => {
                        session.update(cx, |s, cx| s.upsert_split_group(next, cx))?;
                    }
                    None => {
                        session.update(cx, |s, cx| s.remove_split_group(*group, *revision, cx))?;
                    }
                }
                Ok(())
            }
            MultiPageCommand::CloseGlance { .. }
            | MultiPageCommand::ExpandGlance { .. }
            | MultiPageCommand::SplitGlance { .. }
            | MultiPageCommand::OpenGlance { .. }
            | MultiPageCommand::ChooseSplitLayout { .. }
            | MultiPageCommand::SetSplitLayout { .. } => Ok(()),
        }
    }

    fn request_address(&self, cx: &mut App) {
        self.update_session(cx, |s, cx| s.focus_address(true, cx));
    }

    fn request_address_edit_menu(&self, position: Rect, cx: &mut App) {
        self.update_session(cx, |s, cx| s.focus_address_edit_menu(position, || true, cx));
    }

    fn request_command_bar(&self, cx: &mut App) {
        self.update_session(cx, ShellSession::open_launcher);
    }

    fn focus_page(&self, _cx: &mut App) {
        log::debug!("preview: focus returned to page");
    }

    fn query_suggestions(&self, request: NonZeroU32, text: &str, cx: &mut App) {
        let query = text.trim();
        let mut rows = Vec::new();
        if query.is_empty() {
            rows.push(Suggestion {
                kind: SuggestionKind::Search,
                contents: String::from("krypton browser"),
                description: String::from("Search with Google"),
                ..Suggestion::default()
            });
            rows.push(Suggestion {
                kind: SuggestionKind::History,
                contents: String::from("https://kryptonbrowser.org/docs"),
                description: String::from("Krypton Architecture Docs"),
                deletable: true,
                ..Suggestion::default()
            });
        } else {
            rows.push(Suggestion {
                kind: SuggestionKind::Url,
                is_default: true,
                contents: if query.contains('.') {
                    format!("https://{query}")
                } else {
                    query.to_owned()
                },
                description: String::from("Visit"),
                ..Suggestion::default()
            });
            rows.push(Suggestion {
                kind: SuggestionKind::Search,
                contents: query.to_owned(),
                description: String::from("Google Search"),
                ..Suggestion::default()
            });
            rows.push(Suggestion {
                kind: SuggestionKind::OpenTab,
                contents: String::from("https://example.org/workspace"),
                description: format!("Open tab matching {query}"),
                tab_switch: true,
                ..Suggestion::default()
            });
            let _ = SuggestionTextStyle::Url;
        }
        self.update_session(cx, |s, cx| {
            let _ = s.set_suggestions(request, rows, cx);
        });
    }

    fn cancel_suggestions(&self, request: NonZeroU32, _cx: &mut App) {
        log::debug!("preview: cancel_suggestions request={request}");
    }

    fn accept_suggestion(
        &self,
        _request: Option<NonZeroU32>,
        index: usize,
        disposition: Disposition,
        cx: &mut App,
    ) {
        let target = self
            .session
            .borrow()
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .and_then(|session| {
                session
                    .read(cx)
                    .store()
                    .command_bar()
                    .suggestions()
                    .get(index)
                    .map(|row| row.contents.clone())
            });
        if let Some(url) = target {
            self.navigate(&url, disposition, cx);
        }
    }

    fn request_security_menu(&self, _cx: &mut App) {
        log::info!("preview: site security clicked (Context menus land in Phase 6)");
    }

    fn toggle_library(&self, cx: &mut App) {
        let Some(session) = self.session.borrow().clone() else {
            return;
        };
        cx.defer(move |cx| {
            let _toggled = session.update(cx, ShellSession::toggle_library);
        });
    }

    fn library_capabilities(&self) -> LibraryCapabilities {
        FakeLibrary::capabilities()
    }

    fn library_visibility_changed(&self, section: LibrarySection, visible: bool, cx: &mut App) {
        self.library_shown(section, visible, cx);
    }

    fn library_command(
        &self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
        cx: &mut App,
    ) {
        self.run_library(section, item, command, cx);
    }

    fn set_library_history_query(&self, query: &LibraryHistoryQuery, cx: &mut App) -> bool {
        self.query_library(query, cx);
        true
    }

    fn load_more_library_history(&self, generation: u64, cx: &mut App) -> bool {
        self.page_library(generation, cx)
    }

    fn set_library_item_enabled(
        &self,
        _section: LibrarySection,
        item: LibraryItemId,
        enabled: bool,
        cx: &mut App,
    ) -> bool {
        self.switch_library_boost(item, enabled, cx);
        true
    }

    fn save_routing_rule(&self, draft: &RoutingDraft, cx: &mut App) -> bool {
        self.save_library_route(draft, cx)
    }

    fn download_command(&self, id: DownloadId, command: DownloadCommand, cx: &mut App) {
        self.run_download(id, command, cx);
    }

    fn refresh_downloads(&self, _cx: &mut App) {
        log::debug!("preview: refresh downloads on window activation");
    }

    fn request_create_menu(&self, _cx: &mut App) {
        log::info!("preview: Create menu clicked (Space creation lands in Phase 6)");
    }

    fn request_app_menu(&self, _cx: &mut App) {
        log::info!("preview: App menu clicked (App menu lands in Phase 6)");
    }

    fn request_menu(&self, request: MenuRequest, cx: &mut App) {
        self.active_menu
            .set(Some((request.id, request.kind, request.target)));
        let tree = self.build_preview_menu(request.kind, request.target, cx);
        let session = self.session.borrow().clone();
        cx.defer(move |cx| {
            if let Some(session) = session {
                drop(session.update(cx, |s, cx| {
                    let _ = s.show_menu(request.id, tree, cx);
                }));
            }
        });
    }

    fn menu_command(&self, id: NonZeroU32, command_id: i32, cx: &mut App) {
        let Some((active_id, kind, target)) = self.active_menu.get() else {
            log::info!("preview: menu command (id={id}, command={command_id})");
            return;
        };
        if active_id != id {
            return;
        }
        match (kind, command_id) {
            (_, CMD_NEW_TAB) => self.new_tab(cx),
            (_, CMD_TOGGLE_COMPACT) => {
                let next = if self.prefs.get().flags.has(LayoutFlag::CompactMode) {
                    CompactMode::Off
                } else {
                    CompactMode::HideBoth
                };
                self.set_compact_mode(next, cx);
            }
            (_, CMD_TOGGLE_SIDEBAR_RIGHT) => self.toggle_flag(LayoutFlag::SidebarRight, cx),
            (MenuKind::Workspaces, cmd) if cmd >= CMD_SWITCH_SPACE_BASE => {
                let raw = u64::try_from(cmd - CMD_SWITCH_SPACE_BASE).unwrap_or(0);
                if let Some(space_id) = SpaceId::from_raw(raw) {
                    self.select_space(space_id, cx);
                }
            }
            (MenuKind::Tab, CMD_CLOSE_TAB) => {
                if let Some(tab_id) = TabId::from_raw(target) {
                    self.close_tab(tab_id, cx);
                }
            }
            (MenuKind::Security, CMD_RELOAD_TAB) => self.nav_command(NavCommand::Reload, cx),
            (MenuKind::Create, CMD_NEW_SPACE) => {
                self.update_session(cx, |s, cx| s.show_workspace_editor(None, cx));
            }
            (MenuKind::Space, CMD_EDIT_SPACE) => {
                let space = SpaceId::from_raw(target).or_else(|| self.active_space.get());
                self.update_session(cx, |s, cx| s.show_workspace_editor(space, cx));
            }
            _ => log::info!("preview: menu command (id={id}, kind={kind:?}, command={command_id})"),
        }
    }

    fn can_edit_workspaces(&self) -> bool {
        true
    }

    fn can_open_site_settings(&self) -> bool {
        true
    }

    fn can_edit_appearance(&self) -> bool {
        true
    }

    fn can_edit_layout(&self) -> bool {
        true
    }

    fn can_edit_settings(&self) -> bool {
        true
    }

    fn can_invoke_settings(&self) -> bool {
        true
    }

    fn can_set_default_browser(&self) -> bool {
        true
    }

    fn can_choose_search(&self) -> bool {
        true
    }

    fn can_edit_shortcuts(&self) -> bool {
        true
    }

    fn can_sleep_tabs(&self) -> bool {
        true
    }

    fn can_edit_privacy_features(&self) -> bool {
        true
    }

    fn set_privacy_feature(&self, id: PrivacyFeatureId, enabled: bool, cx: &mut App) -> CoreResult {
        if id.get() == ASSISTANT_SWITCH {
            self.assistant.turn(enabled);
        }
        self.update_session_fallible(cx, |session, cx| {
            session.update_store(cx, |store| {
                let Some(mut feature) = store.privacy_features().find(id).cloned() else {
                    return (Changes::EMPTY, Ok(Changes::EMPTY));
                };
                feature.flags.set(PrivacyFeatureFlag::Enabled, enabled);
                match store.upsert_privacy_feature(feature) {
                    Ok(changes) => {
                        let changes = changes | self.assistant.records(store);
                        (changes, Ok(changes))
                    }
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            })
        });
        Ok(())
    }

    fn can_edit_workspace_theme(&self) -> bool {
        true
    }

    fn edit_workspace_theme(
        &self,
        space: Option<SpaceId>,
        theme: &WorkspaceTheme,
        _commit: bool,
        cx: &mut App,
    ) {
        let theme = theme.clone();
        self.update_session_fallible(cx, |s, cx| s.set_workspace_theme(space, theme, cx));
    }

    fn can_edit_boost(&self) -> bool {
        true
    }

    fn can_set_tab_icon(&self) -> bool {
        true
    }

    fn can_onboard(&self) -> bool {
        true
    }

    fn can_answer_glance_prompt(&self) -> bool {
        true
    }

    fn can_dismiss_quick_window_notice(&self) -> bool {
        true
    }

    fn can_promote_quick_window(&self) -> bool {
        true
    }

    fn can_respond_to_permission_prompt(&self) -> bool {
        true
    }

    fn respond_to_permission_prompt(
        &self,
        request: u64,
        _decision: PermissionDecision,
        cx: &mut App,
    ) {
        self.update_session(cx, |s, cx| s.dismiss_permission_prompt(request, cx));
    }

    fn set_layout_prefs(&self, prefs: LayoutPrefs, cx: &mut App) {
        self.apply_prefs(prefs, cx);
    }

    fn set_appearance_prefs(
        &self,
        prefs: AppearancePrefs,
        interface_font: Option<&str>,
        cx: &mut App,
    ) {
        self.update_settings(cx, |_, store| {
            store.set_appearance(prefs, true, interface_font)
        });
    }

    fn can_sync(&self) -> bool {
        true
    }

    fn sync_visibility_changed(&self, visible: bool, cx: &mut App) {
        if visible {
            self.publish_sync(cx);
        }
    }

    fn sync_action(&self, action: &SyncAction, cx: &mut App) -> CoreResult {
        self.sync.act(action);
        self.publish_sync(cx);
        Ok(())
    }

    fn can_edit_look(&self) -> bool {
        true
    }

    fn set_interface_theme(&self, look: InterfaceLook, _themes: &str, cx: &mut App) {
        self.update_session(cx, |session, cx| session.set_look_choice(look, cx));
    }

    fn edit_browser_setting(
        &self,
        request: NonZeroU64,
        setting: BrowserSetting,
        value: u32,
        cx: &mut App,
    ) {
        self.update_settings(cx, |settings, store| {
            settings.edit(store, request, setting, value)
        });
    }

    fn set_default_search_engine(&self, engine: SearchEngineId, cx: &mut App) {
        self.update_settings(cx, |settings, store| settings.choose_engine(store, engine));
    }

    fn can_set_space_profiles(&self) -> bool {
        true
    }

    fn edit_workspace(&self, kind: WorkspaceEditKind, space: &Space, cx: &mut App) {
        let mut next_spaces = self.spaces.borrow().clone();
        let mut next_active = self.active_space.get();
        match kind {
            WorkspaceEditKind::Upsert => {
                if let Some(id) = space.id
                    && let Some(existing) = next_spaces.iter_mut().find(|s| s.id == Some(id))
                {
                    *existing = space.clone();
                } else {
                    let next_raw = next_spaces
                        .iter()
                        .filter_map(|s| s.id.map(SpaceId::get))
                        .max()
                        .unwrap_or(0)
                        + 1;
                    let new_id = SpaceId::from_raw(next_raw);
                    next_spaces.push(Space {
                        id: new_id,
                        ..space.clone()
                    });
                    next_active = new_id;
                }
            }
            WorkspaceEditKind::Remove => {
                if let Some(id) = space.id
                    && next_spaces.len() > 1
                {
                    next_spaces.retain(|s| s.id != Some(id));
                    if next_active == Some(id) {
                        next_active = next_spaces.first().and_then(|s| s.id);
                    }
                }
            }
        }
        (*self.spaces.borrow_mut()).clone_from(&next_spaces);
        self.active_space.set(next_active);
        self.update_session(cx, |s, cx| {
            let _ = s.set_spaces(next_spaces, next_active, cx);
        });
    }

    fn create_space(
        &self,
        space: &Space,
        _profile: Option<ProfileId>,
        _new_profile: &str,
        cx: &mut App,
    ) {
        self.edit_workspace(WorkspaceEditKind::Upsert, space, cx);
    }

    fn set_space_default_container(
        &self,
        space: SpaceId,
        profile: ProfileId,
        container: &str,
        cx: &mut App,
    ) -> CoreResult {
        let id = container.to_owned();
        self.update_session(cx, |s, cx| {
            let _ = s.set_space_default_container(space, profile, id, cx);
        });
        Ok(())
    }

    fn menu_closed(&self, id: NonZeroU32, _cx: &mut App) {
        if self
            .active_menu
            .get()
            .is_some_and(|(active, _, _)| active == id)
        {
            self.active_menu.set(None);
        }
        log::debug!("preview: menu closed (id={id})");
    }

    fn request_space_menu(&self, space: Option<SpaceId>, _cx: &mut App) {
        log::info!("preview: Workspace menu clicked (space={space:?})");
    }

    fn window_command(&self, command: WindowCommand, _cx: &mut App) {
        log::info!("preview: window command {command:?}");
    }
}

fn workspace_theme_for_preset(preset: WorkspacePreset) -> WorkspaceTheme {
    let mut theme = WorkspaceTheme {
        customized: preset != WorkspacePreset::Default,
        scheme: ThemeScheme::System,
        ..WorkspaceTheme::default()
    };
    match preset {
        WorkspacePreset::Default => {
            theme.point_count = 0;
            theme.texture = 0.0;
        }
        WorkspacePreset::Plum => {
            theme.point_count = 1;
            theme.opacity = 0.45;
            theme.points[0] = ThemePoint {
                position: Point { x: 0.5, y: 0.5 },
                color: Color(0xFF5D_566A),
            };
        }
        WorkspacePreset::Ocean => {
            theme.point_count = 1;
            theme.opacity = 0.50;
            theme.points[0] = ThemePoint {
                position: Point { x: 0.5, y: 0.5 },
                color: Color(0xFF3E_6B78),
            };
        }
        WorkspacePreset::SunsetTwoColor => {
            theme.point_count = 2;
            theme.opacity = 0.55;
            theme.points[0] = ThemePoint {
                position: Point { x: 0.25, y: 0.35 },
                color: Color(0xFFDA_7682),
            };
            theme.points[1] = ThemePoint {
                position: Point { x: 0.75, y: 0.65 },
                color: Color(0xFF5D_566A),
            };
        }
        WorkspacePreset::AuroraThreeColor => {
            theme.point_count = 3;
            theme.opacity = 0.60;
            theme.texture = 0.35;
            theme.points[0] = ThemePoint {
                position: Point { x: 0.15, y: 0.25 },
                color: Color(0xFF51_7B6C),
            };
            theme.points[1] = ThemePoint {
                position: Point { x: 0.85, y: 0.30 },
                color: Color(0xFF5B_6EE1),
            };
            theme.points[2] = ThemePoint {
                position: Point { x: 0.50, y: 0.85 },
                color: Color(0xFF99_7096),
            };
        }
    }
    theme
}

const CMD_NEW_TAB: i32 = 100;
const CMD_RELOAD_TAB: i32 = 101;
const CMD_CLOSE_TAB: i32 = 102;
const CMD_TOGGLE_COMPACT: i32 = 103;
const CMD_TOGGLE_SIDEBAR_RIGHT: i32 = 104;
const CMD_SETTINGS: i32 = 105;
const CMD_NEW_SPACE: i32 = 106;
const CMD_EDIT_SPACE: i32 = 107;
const CMD_SWITCH_SPACE_BASE: i32 = 1000;

fn menu_cmd(command_id: i32, label: &str, accelerator: &str) -> MenuItem {
    MenuItem {
        command_id,
        label: label.to_owned(),
        accelerator: accelerator.to_owned(),
        ..MenuItem::default()
    }
}

fn menu_check(command_id: i32, label: &str, checked: bool) -> MenuItem {
    MenuItem {
        command_id,
        kind: MenuItemType::Check,
        checked,
        label: label.to_owned(),
        ..MenuItem::default()
    }
}

fn menu_separator() -> MenuItem {
    MenuItem {
        kind: MenuItemType::Separator,
        ..MenuItem::default()
    }
}

fn menu_title(label: &str) -> MenuItem {
    MenuItem {
        kind: MenuItemType::Title,
        enabled: false,
        label: label.to_owned(),
        ..MenuItem::default()
    }
}

impl FakeBrowser {
    fn build_preview_menu(&self, kind: MenuKind, target: u64, _cx: &App) -> MenuTree {
        let flags = self.prefs.get().flags;
        let compact = flags.has(LayoutFlag::CompactMode);
        let sidebar_right = flags.has(LayoutFlag::SidebarRight);

        let items = match kind {
            MenuKind::App => vec![
                menu_cmd(CMD_NEW_TAB, "New Tab", "Ctrl+T"),
                menu_cmd(CMD_RELOAD_TAB, "Reload", "Ctrl+R"),
                menu_separator(),
                menu_check(CMD_TOGGLE_COMPACT, "Compact Mode", compact),
                menu_check(CMD_TOGGLE_SIDEBAR_RIGHT, "Sidebar on Right", sidebar_right),
                menu_separator(),
                menu_cmd(CMD_SETTINGS, "Settings", "Ctrl+,"),
            ],
            MenuKind::Workspaces => {
                let active = self.active_space.get();
                self.spaces
                    .borrow()
                    .iter()
                    .filter_map(|space| {
                        let space_id = space.id?;
                        let offset = i32::try_from(space_id.get()).unwrap_or(0);
                        Some(MenuItem {
                            command_id: CMD_SWITCH_SPACE_BASE + offset,
                            kind: MenuItemType::Radio,
                            checked: active == Some(space_id),
                            label: space.name.clone(),
                            glyph: space.glyph.clone(),
                            ..MenuItem::default()
                        })
                    })
                    .collect()
            }
            MenuKind::Space => {
                let name = self
                    .active_space
                    .get()
                    .and_then(|id| {
                        self.spaces
                            .borrow()
                            .iter()
                            .find(|s| s.id == Some(id))
                            .map(|s| s.name.clone())
                    })
                    .unwrap_or_else(|| "Workspace".to_owned());
                vec![
                    menu_title(&name),
                    menu_separator(),
                    menu_cmd(CMD_NEW_TAB, "New Tab in Space", "Ctrl+T"),
                    menu_cmd(CMD_EDIT_SPACE, "Edit Workspace…", ""),
                    menu_check(CMD_TOGGLE_COMPACT, "Compact Mode", compact),
                    menu_check(CMD_TOGGLE_SIDEBAR_RIGHT, "Sidebar on Right", sidebar_right),
                ]
            }
            MenuKind::Create => vec![
                menu_cmd(CMD_NEW_SPACE, "New Space…", ""),
                menu_cmd(CMD_NEW_TAB, "New Tab", "Ctrl+T"),
                menu_cmd(CMD_SETTINGS, "Manage Spaces", ""),
            ],
            MenuKind::Security => vec![
                menu_title("Connection is secure"),
                menu_separator(),
                menu_cmd(CMD_RELOAD_TAB, "Reload Site", "Ctrl+R"),
                menu_cmd(CMD_SETTINGS, "Site Settings", ""),
            ],
            MenuKind::Tab => vec![
                menu_cmd(CMD_RELOAD_TAB, "Reload Tab", "Ctrl+R"),
                menu_separator(),
                menu_cmd(CMD_CLOSE_TAB, "Close Tab", "Ctrl+W"),
            ],
            MenuKind::Sidebar => vec![
                menu_cmd(CMD_NEW_TAB, "New Tab", "Ctrl+T"),
                menu_separator(),
                menu_check(CMD_TOGGLE_COMPACT, "Compact Mode", compact),
                menu_check(CMD_TOGGLE_SIDEBAR_RIGHT, "Sidebar on Right", sidebar_right),
            ],
            MenuKind::BackHistory
            | MenuKind::ForwardHistory
            | MenuKind::Reload
            | MenuKind::Action
            | MenuKind::Settings
            | MenuKind::Theme
            | MenuKind::Page
            | MenuKind::Library
            | MenuKind::NewTab
            | MenuKind::Inbox
            | MenuKind::SiteData
            | MenuKind::SidebarLayout
            | MenuKind::Download
            | MenuKind::LibraryItem
            | MenuKind::QuickWindowSpaces
            | MenuKind::QuickWindowProfiles
            | MenuKind::NewTabContainers => {
                vec![menu_title(&format!("{kind:?} ({target})"))]
            }
        };

        MenuTree {
            menus: vec![items],
            ..MenuTree::default()
        }
    }
}

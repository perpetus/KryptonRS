//! Shared browser shell session mounted by `kr_preview` and `kr_embed`.
//!
//! Owns the single [`Store`] per shell, computes [`ShellLayout`] strictly
//! through `kr_core::layout::shell_layout::compute_layout`, maps [`Changes`]
//! (`Flags<Dirty>`) to narrow entity notifications in the same turn, and
//! executes host effects and drag intents outside the `Store` borrow.

mod address_engine;
mod appearance_editors;
mod assistant;
mod browser_dialogs;
mod chat_panel;
mod chrome_text;
mod closing;
pub(crate) mod commands;
mod containers;
mod dictation;
mod feed_folder;
mod find_bar;
pub(crate) mod inbox;
pub(crate) mod library;
mod library_media;
pub(crate) mod live_folder;
pub(crate) mod look;
mod multi_page;
mod onboarding;
mod plugins;
mod program_bar;
pub(crate) mod rename;
pub(crate) mod rename_flyout;
mod sidebar_slide;
mod spaces;
mod start_page;
mod sync;
mod tab_commands;
mod window_buttons;
pub use window_buttons::WindowButtonPointer;

use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, Global, Pixels,
    Point as GpuiPoint, RenderImage, Subscription, WindowId, px,
};
use kr_core::{
    core::{
        color::Color,
        geometry::{Point, Rect},
        ids::{FolderId, ImageId, ProfileId, SpaceId, SplitGroupId, TabId, TaskId},
        result::Result as CoreResult,
    },
    layout::{
        page_frame::frame_page,
        shell_layout::{ShellLayout, ShellLayoutInput, compute_layout},
        window_buttons::WindowButtonTargets,
    },
    model::{
        browser_tools::{PermissionPrompt, TaskColumn, TaskFilter},
        containers::{Container, ContainerCatalog, ContainerEdit},
        folder::Folder,
        layout::{CompactMode, LayoutFlag, LayoutPrefs, TabLayout, ToolbarLayout, tab_layout_of},
        loading_progress::LoadProgressUpdate,
        menu::{MenuKind, MenuTree},
        multi_page::split::SplitGroup,
        navigation::NavState,
        space::{ProfileChoice, Space, SpaceProfile},
        space_creation::{PendingSpaceDraft, SpaceCreationState},
        suggestions::Suggestion,
        tabs::{Tab, TabPreviewData},
        window::{
            Element, NativeTitleBarMetrics, QuickWindowInfo, Theme as CoreTheme, WindowFlag,
            WindowState,
        },
        workspace_swipe::{WorkspaceSwipeInput, WorkspaceSwipePhase},
        workspace_theme::WorkspaceTheme,
    },
    presentation::{
        multi_page::SplitDrop,
        theme_gradient::{ThemeGradient, sample_theme_gradient},
    },
    state::{
        container_follow_up::PendingContainerDefault,
        store::{
            Changes, Dirty, MenuUpdate, OpenMenu, Store, WindowUpdate,
            drag::{SplitDropCommand, SplitSide, TabDrop},
        },
    },
};
use kr_ui::{Appearance, BundledFontLoader, ChromeInk, InstalledFonts, Theme, color::mix};

use crate::{
    Browser, ChromeRoot, ChromeRootEvent, ChromeSurface, EdgeHoverState, MultiPageCommand,
    ShellHost, TextInputSurface,
    address::{
        effects::{dispatch_address_effects, run_focus_address, run_open_launcher},
        progress::AddressProgressState,
    },
    appearance_sync::{ThemeSurfaceKey, system_transparency},
    browser_tools::BrowserToolsHost,
    chrome::{
        backdrop::{resolve_gradient, retain_backdrop_surface, sync_backdrop_surface},
        caption_controls::{
            AssembleOutcome, CaptionControlsCollector, MenuAnchors, RevealMeasureState,
        },
        gradient_renderer::GradientSurface,
        gradient_transition::{BlendBatch, ChromeInkBlend},
        image_cache::StoreImageCache,
        reveal_material,
        workspace_backdrop_swipe::{SLOT_COUNT, SwipeLayer, WorkspaceBackdropSwipe},
    },
    command_bar::CommandBarHost,
    header::tab_strip::HorizontalTabStrip,
    inbox::InboxHost,
    menu::{LocalFolderMenuRequest, MenuHost},
    notification::NotificationHost,
    permission_prompt::PermissionPromptHost,
    settings::SettingsHost,
    sidebar::{SidebarChrome, SidebarSplitter},
    tab_preview::TabPreviewHost,
    tab_switcher::TabSwitcherHost,
};

/// System pointer drag threshold `(SM_CXDRAG, SM_CYDRAG)` in physical pixels
/// (`tab_list_drag.cpp:39-41`).
#[derive(Clone, Copy, Debug)]
struct DragThresholdGlobal {
    dx: f32,
    dy: f32,
}

impl Global for DragThresholdGlobal {}

/// Registers the platform's system pointer drag threshold `(dx, dy)` in
/// physical pixels (`SM_CXDRAG`, `SM_CYDRAG`).
pub fn init_drag_threshold(threshold: (f32, f32), cx: &mut App) {
    cx.set_global(DragThresholdGlobal {
        dx: threshold.0.max(1.0),
        dy: threshold.1.max(1.0),
    });
}

/// Returns the configured physical-pixel drag threshold `(dx, dy)`, defaulting
/// to Windows' standard `(4.0, 4.0)`.
#[must_use]
pub fn drag_threshold_px(cx: &App) -> (f32, f32) {
    cx.try_global::<DragThresholdGlobal>()
        .map_or((4.0, 4.0), |g| (g.dx, g.dy))
}

/// Zero-sized entity used as a narrow GPUI notification channel for feature
/// slices mapped from [`kr_core::state::store::Dirty`] bits.
#[derive(Default)]
pub struct DirtySignal;

/// What this tab shows changed, while the list of tabs stayed as it is. Views of the sidebar
/// that don't draw the tab stay as they are too.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TabDetails(pub(crate) TabId);

impl EventEmitter<TabDetails> for DirtySignal {}

/// Shared per-shell session driving all [`crate::ChromeRoot`] surfaces.
///
/// Owns one [`Store`] per ABI shell / preview window and routes [`Changes`]
/// into scoped feature entities without rebuilding unrelated subtrees.
pub struct ShellSession {
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    store: Store,
    plugins: plugins::WindowPlugins,
    toolbar_actions: crate::toolbar::ToolbarActions,
    image_cache: RefCell<StoreImageCache>,
    presented: bool,
    /// Last published window activation; the media deck's playback notes follow it.
    window_active: bool,
    window_maximized: bool,
    edge_hover: EdgeHoverState,
    surface_hover: EdgeHoverState,
    layout: ShellLayout,
    splitter_dragging: Rc<Cell<bool>>,
    sidebar: Entity<SidebarChrome>,
    splitter: Entity<SidebarSplitter>,
    horizontal_strip: Entity<HorizontalTabStrip>,
    sidebar_signal: Entity<DirtySignal>,
    splitter_signal: Entity<DirtySignal>,
    horizontal_strip_signal: Entity<DirtySignal>,
    toolbar_signal: Entity<DirtySignal>,
    onboarding_signal: Entity<DirtySignal>,
    menu_signal: Entity<DirtySignal>,
    tab_preview_signal: Entity<DirtySignal>,
    inbox_signal: Entity<DirtySignal>,
    tab_switcher_signal: Entity<DirtySignal>,
    multi_page_signal: Entity<DirtySignal>,
    multi_page_host: Entity<crate::multi_page::MultiPageHost>,
    answered_glance: Option<kr_core::model::multi_page::glance::GlanceIdentity>,
    command_bar_signal: Entity<DirtySignal>,
    library_signal: Entity<DirtySignal>,
    download_shelf: Entity<crate::downloads::DownloadShelf>,
    media_deck: Entity<crate::media::MediaDeck>,
    library_refresh_pending: bool,
    editors_signal: Entity<DirtySignal>,
    appearance_host: Option<Entity<appearance_editors::AppearanceHost>>,
    dialogs: browser_dialogs::SessionDialogs,
    find_bar: find_bar::SessionFindBar,
    program_bar: program_bar::SessionProgramBar,
    settings_signal: Entity<DirtySignal>,
    browser_tools_signal: Entity<DirtySignal>,
    notification_signal: Entity<DirtySignal>,
    loading_signal: Entity<DirtySignal>,
    quick_window_signal: Entity<DirtySignal>,
    address_progress: Entity<AddressProgressState>,
    command_bar: Entity<CommandBarHost>,
    menu_host: Entity<MenuHost>,
    tab_preview_host: Entity<TabPreviewHost>,
    inbox_host: Entity<InboxHost>,
    tab_switcher_host: Entity<TabSwitcherHost>,
    permission_prompt_host: Entity<PermissionPromptHost>,
    #[expect(
        dead_code,
        reason = "retained for notification_signal subscription lifetime"
    )]
    notification_host: Entity<NotificationHost>,
    #[expect(
        dead_code,
        reason = "retained for browser_tools_signal subscription lifetime"
    )]
    browser_tools_host: Entity<BrowserToolsHost>,
    #[expect(
        dead_code,
        reason = "retained for settings_signal subscription lifetime"
    )]
    settings_host: Entity<SettingsHost>,
    last_notification: Option<(u64, String)>,
    notification_serial: u64,
    next_tab_preview_request: u32,
    local_folder_menu: Option<LocalFolderMenuRequest>,
    folder_menu_serial: u32,
    /// Tabs behind the open-tab rows of the New Tab menu.
    new_tab_menu_tabs: Vec<TabId>,
    container_default: Option<PendingContainerDefault>,
    new_container_requested: bool,
    sidebar_menu_keep_open: bool,
    toolbar_menu_keep_open: bool,
    next_space_draft_request: u64,
    committed_space_draft: Option<SpaceId>,
    active_text_input: Option<TextInputSurface>,
    address_edit_request: Option<crate::command_bar::AddressEditRequest>,
    rename: rename::RenameState,
    input_generation: u64,
    sidebar_backdrop: Entity<GradientSurface>,
    toolbar_backdrop: Entity<GradientSurface>,
    sidebar_reveal_backdrop: Entity<GradientSurface>,
    toolbar_reveal_backdrop: Entity<GradientSurface>,
    library_backdrop: Entity<GradientSurface>,
    onboarding_backdrop: Entity<GradientSurface>,
    start_page: start_page::SessionStartPage,
    chat: chat_panel::SessionChat,
    /// The search bar held a chat after the last change.
    chatting: bool,
    /// The text that the search engine was last asked about, for a chat field.
    searched: String,
    /// Where first-run setup's card is going, in window client DIPs.
    onboarding_card: Rect,
    /// The browser was told that something shows sync.
    sync_watched: bool,
    library_placement: library::LibraryPlacement,
    library_media: library_media::MediaReport,
    library_motion: Entity<crate::library::motion::LibraryMotion>,
    library_origin: Rc<Cell<GpuiPoint<Pixels>>>,
    library_pulse_surfaces: crate::library::PulseSurfaces,
    /// Neighbouring workspace backdrop faded in while a swipe drags the strip.
    workspace_swipe_backdrop: WorkspaceBackdropSwipe,
    last_theme_surface: Option<ThemeSurfaceKey>,
    theme_owner: gpui::EntityId,
    host_theme: bool,
    last_gradient_space: Option<SpaceId>,
    workspace_ink: Option<ChromeInk>,
    workspace_ink_blend: Option<ChromeInkBlend>,
    caption_controls: Rc<RefCell<CaptionControlsCollector>>,
    sidebar_slide: sidebar_slide::SidebarSlide,
    sidebar_reveal_state: RevealMeasureState,
    toolbar_reveal_state: RevealMeasureState,
    reveal_subscriptions: Vec<Subscription>,
    pending_reveal_roots: Vec<Entity<ChromeRoot>>,
    caption_defer_scheduled: bool,
    /// Docked chrome leaves its backdrop unpainted over the host's native
    /// window material or transparent chrome (`shell_view.cpp` `native || clear`).
    docked_chrome_clear: bool,
    /// Chrome that slides over the page brings the window's material along.
    reveal_chrome_clear: bool,
    window_button_pointer: Option<WindowButtonPointer>,
    /// Re-applies the interface font once a bundled font finishes loading.
    _font_observer: Subscription,
}

/// Creates a new [`ShellSession`] for one browser window / ABI shell instance.
pub fn create_session(
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    cx: &mut App,
) -> Entity<ShellSession> {
    create_session_with_theme(browser, host, None, cx)
}

/// Creates a session with the host's initial appearance before mounting chrome.
pub fn create_session_with_theme(
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    theme: Option<CoreTheme>,
    cx: &mut App,
) -> Entity<ShellSession> {
    cx.new(|cx| ShellSession::new(browser, host, theme, cx))
}

impl ShellSession {
    fn new(
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        theme: Option<CoreTheme>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut store = Store::default();
        store.set_engines_editable(browser.can_choose_search());
        let _first = store.set_system_look(look::desktop_look());
        if let Some(theme) = theme {
            let _initial_theme = store.set_theme(theme);
        }
        let _transparency = store.set_window_transparency(system_transparency(cx));
        let weak_self = cx.entity().downgrade();
        let sidebar_signal = cx.new(|_| DirtySignal);
        let editors_signal = cx.new(|_| DirtySignal);
        let splitter_signal = cx.new(|_| DirtySignal);
        let horizontal_strip_signal = cx.new(|_| DirtySignal);
        let splitter_dragging = Rc::new(Cell::new(false));
        let caption_controls = Rc::new(RefCell::new(CaptionControlsCollector::default()));
        let sidebar = cx.new(|cx| {
            SidebarChrome::new(
                weak_self.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &sidebar_signal,
                &editors_signal,
                Rc::clone(&caption_controls),
                cx,
            )
        });
        let splitter = cx.new(|cx| {
            SidebarSplitter::new(
                weak_self.clone(),
                Rc::clone(&browser),
                &splitter_signal,
                Rc::clone(&splitter_dragging),
                cx,
            )
        });
        let horizontal_strip = cx.new(|cx| {
            HorizontalTabStrip::new(
                weak_self,
                Rc::clone(&browser),
                &horizontal_strip_signal,
                Rc::clone(&caption_controls),
                cx,
            )
        });
        let toolbar_signal = cx.new(|_| DirtySignal);
        let onboarding_signal = cx.new(|_| DirtySignal);
        let menu_signal = cx.new(|_| DirtySignal);
        let tab_preview_signal = cx.new(|_| DirtySignal);
        let inbox_signal = cx.new(|_| DirtySignal);
        let tab_switcher_signal = cx.new(|_| DirtySignal);
        let multi_page_signal = cx.new(|_| DirtySignal);
        let command_bar_signal = cx.new(|_| DirtySignal);
        let library_signal = cx.new(|_| DirtySignal);
        let settings_signal = cx.new(|_| DirtySignal);
        let browser_tools_signal = cx.new(|_| DirtySignal);
        let notification_signal = cx.new(|_| DirtySignal);
        let loading_signal = cx.new(|_| DirtySignal);
        let quick_window_signal = cx.new(|_| DirtySignal);
        let weak_session = cx.weak_entity();
        let multi_page_host = cx.new(|cx| {
            crate::multi_page::MultiPageHost::new(
                weak_session.clone(),
                Rc::clone(&host),
                &multi_page_signal,
                cx,
            )
        });
        let multi_page_release = multi_page_host.clone();
        cx.on_release(move |_, cx| {
            multi_page_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let quick_window_cards = cx.new(|cx| {
            crate::quick_window::QuickWindowCards::new(
                weak_session.clone(),
                Rc::clone(&host),
                &quick_window_signal,
                cx,
            )
        });
        cx.on_release(move |_, cx| {
            quick_window_cards.update(cx, |cards, cx| cards.destroy(cx));
        })
        .detach();
        let download_shelf = cx.new(|cx| {
            crate::downloads::DownloadShelf::new(weak_session.clone(), &library_signal, cx)
        });
        cx.observe(&download_shelf, |session, _, cx| {
            session.sidebar_signal.update(cx, |_, cx| cx.notify());
            session.toolbar_signal.update(cx, |_, cx| cx.notify());
        })
        .detach();
        let media_deck =
            cx.new(|cx| crate::media::MediaDeck::new(weak_session.clone(), &library_signal, cx));
        let mut media_cards = 0;
        cx.observe(&media_deck, move |session, deck, cx| {
            // The bars around the cards only change with how many there are.
            let cards = deck.read(cx).cards();
            if std::mem::replace(&mut media_cards, cards) == cards {
                return;
            }
            session.sidebar_signal.update(cx, |_, cx| cx.notify());
            session.toolbar_signal.update(cx, |_, cx| cx.notify());
        })
        .detach();
        let address_progress =
            cx.new(|cx| AddressProgressState::new(weak_session.clone(), &loading_signal, cx));
        let command_bar_host = cx.new(|cx| {
            CommandBarHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &command_bar_signal,
                cx,
            )
        });
        let command_bar_release = command_bar_host.clone();
        cx.on_release(move |_, cx| {
            command_bar_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let menu_host = cx.new(|cx| {
            MenuHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &menu_signal,
                cx,
            )
        });
        let menu_release = menu_host.clone();
        cx.on_release(move |_, cx| {
            menu_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let tab_preview_host = cx.new(|cx| {
            TabPreviewHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &tab_preview_signal,
                cx,
            )
        });
        let tab_preview_release = tab_preview_host.clone();
        cx.on_release(move |_, cx| {
            tab_preview_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let inbox_host = cx.new(|cx| {
            InboxHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &inbox_signal,
                &menu_signal,
                cx,
            )
        });
        let inbox_release = inbox_host.clone();
        cx.on_release(move |_, cx| {
            inbox_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let tab_switcher_host = cx.new(|cx| {
            TabSwitcherHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &tab_switcher_signal,
                cx,
            )
        });
        let tab_switcher_release = tab_switcher_host.clone();
        cx.on_release(move |_, cx| {
            tab_switcher_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let permission_prompt_host = cx.new(|cx| {
            PermissionPromptHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &browser_tools_signal,
                cx,
            )
        });
        let permission_prompt_release = permission_prompt_host.clone();
        cx.on_release(move |_, cx| {
            permission_prompt_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let notification_host = cx.new(|cx| {
            NotificationHost::new(
                weak_session.clone(),
                Rc::clone(&host),
                &notification_signal,
                cx,
            )
        });
        let notification_release = notification_host.clone();
        cx.on_release(move |_, cx| {
            notification_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let browser_tools_host = cx.new(|cx| {
            BrowserToolsHost::new(
                weak_session.clone(),
                Rc::clone(&browser),
                Rc::clone(&host),
                &browser_tools_signal,
                cx,
            )
        });
        let browser_tools_release = browser_tools_host.clone();
        cx.on_release(move |_, cx| {
            browser_tools_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        let settings_host = cx.new(|cx| {
            SettingsHost::new(
                weak_session,
                Rc::clone(&browser),
                Rc::clone(&host),
                &settings_signal,
                cx,
            )
        });
        let settings_release = settings_host.clone();
        cx.on_release(move |_, cx| {
            settings_release.update(cx, |host, cx| host.destroy(cx));
        })
        .detach();
        cx.on_release(|session: &mut Self, cx| session.rename.destroy(cx))
            .detach();
        let sidebar_backdrop = cx.new(|_| GradientSurface::new());
        let toolbar_backdrop = cx.new(|_| GradientSurface::new());
        let sidebar_reveal_backdrop = cx.new(|_| GradientSurface::new());
        let toolbar_reveal_backdrop = cx.new(|_| GradientSurface::new());
        let library_backdrop = cx.new(|_| GradientSurface::new());
        let onboarding_backdrop = cx.new(|_| GradientSurface::following());
        let start_page = start_page::SessionStartPage::new(cx);
        let chat = chat_panel::SessionChat::new(cx);
        let swipe_slots: [Entity<GradientSurface>; SLOT_COUNT] =
            std::array::from_fn(|_| cx.new(|_| GradientSurface::new()));
        for slot in &swipe_slots {
            cx.observe(slot, |session, _, cx| {
                if session.workspace_swipe_backdrop.is_active() {
                    session.notify_backdrop_surfaces(cx);
                }
            })
            .detach();
        }

        let font_observer = cx.observe_global::<BundledFontLoader>(|this, cx| {
            this.sync_window_theme(cx);
        });
        cx.observe_global::<InstalledFonts>(Self::sync_window_theme)
            .detach();
        let theme_owner = cx.entity_id();
        cx.on_release(move |_: &mut Self, cx| kr_ui::remove_window_theme(theme_owner, cx))
            .detach();
        cx.observe_global::<Theme>(ShellSession::refresh_theme)
            .detach();
        let mut session = Self {
            browser,
            host,
            store,
            plugins: plugins::WindowPlugins::default(),
            toolbar_actions: crate::toolbar::ToolbarActions::default(),
            image_cache: RefCell::new(StoreImageCache::default()),
            presented: false,
            window_active: false,
            window_maximized: false,
            edge_hover: EdgeHoverState::default(),
            surface_hover: EdgeHoverState::default(),
            layout: ShellLayout::default(),
            splitter_dragging,
            sidebar,
            splitter,
            horizontal_strip,
            sidebar_signal,
            splitter_signal,
            horizontal_strip_signal,
            toolbar_signal,
            onboarding_signal,
            menu_signal,
            tab_preview_signal,
            inbox_signal,
            tab_switcher_signal,
            multi_page_signal,
            multi_page_host,
            answered_glance: None,
            command_bar_signal,
            library_signal,
            download_shelf,
            media_deck,
            library_refresh_pending: false,
            editors_signal,
            appearance_host: None,
            dialogs: browser_dialogs::SessionDialogs::default(),
            find_bar: find_bar::SessionFindBar::default(),
            program_bar: program_bar::SessionProgramBar::default(),
            settings_signal,
            browser_tools_signal,
            notification_signal,
            loading_signal,
            quick_window_signal,
            address_progress,
            command_bar: command_bar_host,
            menu_host,
            tab_preview_host,
            inbox_host,
            tab_switcher_host,
            permission_prompt_host,
            notification_host,
            browser_tools_host,
            settings_host,
            last_notification: None,
            notification_serial: 0,
            next_tab_preview_request: 0,
            local_folder_menu: None,
            folder_menu_serial: 0,
            new_tab_menu_tabs: Vec::new(),
            container_default: None,
            new_container_requested: false,
            sidebar_menu_keep_open: false,
            toolbar_menu_keep_open: false,
            next_space_draft_request: 0,
            committed_space_draft: None,
            active_text_input: None,
            input_generation: 0,
            address_edit_request: None,
            rename: rename::RenameState::default(),
            sidebar_backdrop,
            toolbar_backdrop,
            sidebar_reveal_backdrop,
            toolbar_reveal_backdrop,
            library_backdrop,
            onboarding_backdrop,
            start_page,
            chat,
            chatting: false,
            searched: String::new(),
            onboarding_card: Rect::default(),
            sync_watched: false,
            library_placement: library::LibraryPlacement::default(),
            library_media: library_media::MediaReport::default(),
            library_origin: Rc::default(),
            library_pulse_surfaces: Rc::default(),
            library_motion: cx.new(|_| crate::library::motion::LibraryMotion::default()),
            workspace_swipe_backdrop: WorkspaceBackdropSwipe::new(swipe_slots),
            last_theme_surface: None,
            theme_owner,
            host_theme: theme.is_some(),
            last_gradient_space: None,
            workspace_ink: None,
            workspace_ink_blend: None,
            caption_controls,
            sidebar_slide: sidebar_slide::SidebarSlide::default(),
            sidebar_reveal_state: RevealMeasureState::Inactive,
            toolbar_reveal_state: RevealMeasureState::Inactive,
            reveal_subscriptions: Vec::with_capacity(2),
            pending_reveal_roots: Vec::with_capacity(2),
            caption_defer_scheduled: false,
            docked_chrome_clear: false,
            reveal_chrome_clear: false,
            window_button_pointer: None,
            _font_observer: font_observer,
        };
        session.sync_window_theme(cx);
        session.recompute_layout(cx);
        session
    }

    /// Borrows the per-shell [`Store`] for view rendering.
    #[must_use]
    pub const fn store(&self) -> &Store {
        &self.store
    }

    /// Resolves `id` from `Store::images()` using the shell's decoded bitmap cache.
    #[must_use]
    pub(crate) fn resolve_image(&self, id: ImageId) -> Option<Arc<RenderImage>> {
        self.image_cache
            .borrow_mut()
            .resolve(id, self.store.images())
    }

    /// Runs a [`Store`] mutation from the host ABI and publishes its [`Dirty`]
    /// bits (`docs/embed-design.md`).
    ///
    /// `f` only mutates [`Store`]; outbound host effects come back in `R` and
    /// the caller dispatches them through `cx.defer`, never inside this lease.
    pub fn update_store<R>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Store) -> (Changes, R),
    ) -> R {
        let (changes, result) = f(&mut self.store);
        self.apply_changes(changes, cx);
        result
    }

    /// Publishes incremental Library records once per foreground dispatch.
    /// Other changes preserve normal session routing.
    pub fn update_catalog_store<R>(
        &mut self,
        cx: &mut Context<Self>,
        mutation: impl FnOnce(&mut Store) -> (Changes, R),
    ) -> R {
        let (changes, result) = mutation(&mut self.store);
        if changes == Changes::from(Dirty::Library) {
            self.queue_library_refresh(cx);
        } else {
            self.apply_changes(changes, cx);
        }
        result
    }

    /// Whether this profile/session is currently presented on the host frame.
    #[must_use]
    pub const fn presented(&self) -> bool {
        self.presented
    }

    /// Currently pending or visible menu snapshot owned by [`Store`].
    #[must_use]
    pub const fn menu(&self) -> Option<&OpenMenu> {
        self.store.menu()
    }

    /// Current computed shell geometry in window client DIPs.
    #[must_use]
    pub const fn layout(&self) -> ShellLayout {
        self.layout
    }

    /// Current saved layout preferences from [`Store`].
    #[must_use]
    pub const fn layout_prefs(&self) -> LayoutPrefs {
        *self.store.window().prefs()
    }

    /// Current client window bounds and scale from [`Store`].
    #[must_use]
    pub const fn window_state(&self) -> WindowState {
        self.store.window().window
    }

    /// Current active page navigation and address state from [`Store`].
    #[must_use]
    pub const fn nav_state(&self) -> &NavState {
        self.store.navigation().nav()
    }

    /// Current active workspace gradient theme borrowed from [`Store::themes`].
    #[must_use]
    pub fn active_workspace_theme(&self) -> Option<&WorkspaceTheme> {
        self.store
            .themes()
            .theme_for(self.store.workspaces().active(), self.store.onboarding())
    }

    pub(crate) fn control_ink(&self, cx: &App) -> (ChromeInk, bool) {
        let theme = self.resolved_theme(cx);
        if let Some(blend) = self
            .workspace_ink_blend
            .as_ref()
            .filter(|_| theme.animations_enabled(cx))
        {
            blend.sample(Instant::now())
        } else {
            (theme.chrome_ink, false)
        }
    }

    /// Active workspace grain texture strength (`0.0..=1.0`).
    #[must_use]
    pub fn workspace_texture(&self) -> f32 {
        self.active_workspace_theme().map_or(0.0, |t| t.texture)
    }

    /// Active tab's sampled top colour when seamless toolbar tinting is enabled.
    #[must_use]
    pub fn seamless_page_color(&self) -> Option<Color> {
        if self.store.draws_start_page() || self.layout.chat_page {
            return None;
        }
        let tabs = self.store.tabs();
        let active = tabs.active()?;
        let color = tabs.find(active)?.page_color;
        (color.0 != 0).then_some(color)
    }

    /// Browser intent callback boundary.
    #[must_use]
    pub const fn browser(&self) -> &Rc<dyn Browser> {
        &self.browser
    }

    /// Host window/popup anchor callback boundary.
    #[must_use]
    pub const fn host(&self) -> &Rc<dyn ShellHost> {
        &self.host
    }

    /// Narrow notification channel for page load progress.
    pub(crate) fn loading_signal(&self) -> Entity<DirtySignal> {
        self.loading_signal.clone()
    }

    /// Narrow notification channel for toolbar/header and active-tab consumers.
    #[must_use]
    pub fn toolbar_signal(&self) -> Entity<DirtySignal> {
        self.toolbar_signal.clone()
    }

    /// Narrow notification channel for onboarding views.
    #[must_use]
    pub fn onboarding_signal(&self) -> Entity<DirtySignal> {
        self.onboarding_signal.clone()
    }

    /// Narrow notification channel for the vertical sidebar chrome.
    #[must_use]
    pub fn sidebar_signal(&self) -> Entity<DirtySignal> {
        self.sidebar_signal.clone()
    }

    /// Re-evaluates reveal/layout state after a deferred drag end (`splitter_dragging`).
    pub(crate) fn recompute_layout_after_drag(&mut self, cx: &mut Context<Self>) {
        let _ = self.recompute_layout(cx);
    }

    /// Whether the pointer is dragging the sidebar's edge.
    #[must_use]
    pub fn resizing_sidebar(&self) -> bool {
        self.splitter_dragging.get()
    }

    /// Narrow notification channel notified exclusively on explicit menu effects.
    #[must_use]
    pub fn menu_signal(&self) -> Entity<DirtySignal> {
        self.menu_signal.clone()
    }

    /// Narrow notification channel for tab hover preview consumers.
    #[must_use]
    pub fn tab_preview_signal(&self) -> Entity<DirtySignal> {
        self.tab_preview_signal.clone()
    }

    /// Narrow notification channel for the Ctrl+Tab switcher.
    #[must_use]
    pub fn tab_switcher_signal(&self) -> Entity<DirtySignal> {
        self.tab_switcher_signal.clone()
    }

    /// Narrow notification channel for the command bar / address popup.
    #[must_use]
    pub fn command_bar_signal(&self) -> Entity<DirtySignal> {
        self.command_bar_signal.clone()
    }

    /// Narrow notification channel for the Library panel.
    #[must_use]
    pub fn library_signal(&self) -> Entity<DirtySignal> {
        self.library_signal.clone()
    }

    pub(crate) fn download_shelf(&self) -> Entity<crate::downloads::DownloadShelf> {
        self.download_shelf.clone()
    }

    pub(crate) fn media_deck(&self) -> Entity<crate::media::MediaDeck> {
        self.media_deck.clone()
    }

    /// Narrow notification channel for theme, workspace, live-folder, and Boost editors.
    #[must_use]
    pub fn editors_signal(&self) -> Entity<DirtySignal> {
        self.editors_signal.clone()
    }

    /// Narrow notification channel for Settings views.
    #[must_use]
    pub fn settings_signal(&self) -> Entity<DirtySignal> {
        self.settings_signal.clone()
    }

    /// Narrow notification channel for Task Manager and Site Permissions views.
    #[must_use]
    pub fn browser_tools_signal(&self) -> Entity<DirtySignal> {
        self.browser_tools_signal.clone()
    }

    /// Narrow notification channel for transient inline browser notifications.
    #[must_use]
    pub fn notification_signal(&self) -> Entity<DirtySignal> {
        self.notification_signal.clone()
    }

    /// Active transient notification `(serial, text)`, if any.
    #[must_use]
    pub fn notification(&self) -> Option<(u64, &str)> {
        self.last_notification
            .as_ref()
            .map(|(serial, text)| (*serial, text.as_str()))
    }

    /// Publishes a transient inline notification toast (`shell.cpp` /
    /// `browser_settings_controller.cpp:7-12`).
    pub fn show_notification(&mut self, text: String, cx: &mut Context<Self>) -> CoreResult {
        if text.is_empty() || text.len() > 4096 {
            return Err(kr_core::core::result::Error::new(
                kr_core::core::result::ErrorCode::InvalidArgument,
                "Invalid notification text",
            ));
        }
        self.notification_serial = self.notification_serial.wrapping_add(1);
        self.last_notification = Some((self.notification_serial, text));
        self.notification_signal.update(cx, |_, cx| cx.notify());
        Ok(())
    }

    /// Whether a grabbing transient chrome surface currently owns focus/input
    /// (used to block passive hover cards and new Ctrl+Tab sessions).
    #[must_use]
    pub fn has_owning_transient_surface(&self) -> bool {
        self.store.menu().is_some()
            || self.store.multi_page().chooser().is_some()
            || self.local_folder_menu.is_some()
            || self.store.command_bar_open()
            || self.library_open()
            || self.rename.editor.is_some()
            || self.rename.flyout_open()
            || self.store.tab_switcher().open
            || self.store.permissions().prompt().is_some()
    }

    /// Allocates a non-zero preview request id and starts a hover preview in [`Store`].
    pub fn begin_tab_preview(&mut self, tab: TabId, cx: &mut Context<Self>) -> u32 {
        self.next_tab_preview_request = self.next_tab_preview_request.wrapping_add(1);
        if self.next_tab_preview_request == 0 {
            self.next_tab_preview_request = 1;
        }
        let request = self.next_tab_preview_request;
        let changes = self.store.begin_tab_preview(tab, request);
        self.apply_changes(changes, cx);
        request
    }

    /// Ends a matching tab preview request in [`Store`].
    pub fn end_tab_preview(&mut self, request: u32, cx: &mut Context<Self>) {
        let changes = self.store.end_tab_preview(request);
        self.apply_changes(changes, cx);
    }

    /// Schedules a tab's hover panel at `anchor` (client DIPs): its inbox for a
    /// mail tab, else the passive card.
    pub fn schedule_tab_preview(
        &self,
        tab: TabId,
        anchor: Rect,
        pointer: bool,
        cx: &mut Context<Self>,
    ) {
        let card = self.tab_preview_host.clone();
        let inbox = self.inbox_host.clone();
        let shows_inbox = pointer && self.shows_inbox(tab);
        cx.defer(move |cx| {
            if shows_inbox {
                card.update(cx, |card, cx| card.dismiss(false, cx));
                inbox.update(cx, |inbox, cx| inbox.enter_tab(tab, anchor, cx));
            } else {
                inbox.update(cx, |inbox, cx| inbox.leave_tab(None, cx));
                card.update(cx, |card, cx| card.schedule(tab, anchor, pointer, cx));
            }
        });
    }

    /// Records a real pointer exit from `tab` for hover preview suppression.
    pub fn note_tab_preview_exit(&self, tab: TabId, cx: &mut Context<Self>) {
        let card = self.tab_preview_host.clone();
        let inbox = self.inbox_host.clone();
        cx.defer(move |cx| {
            card.update(cx, |card, cx| card.note_exit(tab, cx));
            inbox.update(cx, |inbox, cx| inbox.leave_tab(Some(tab), cx));
        });
    }

    /// Whether a hover card, an inbox or a tab strip that waits for the pointer
    /// to leave needs to hear of every move.
    #[must_use]
    pub fn pointer_followed(&self, cx: &App) -> bool {
        self.inbox_host.read(cx).has_pointer_target()
            || self.tab_preview_host.read(cx).has_pointer_target()
            || self.is_horizontal_closing_active(cx)
    }

    /// Revalidates pointer-triggered tab previews on native pointer dispatch,
    /// including moves from a hosted tab strip onto the page.
    pub fn refresh_tab_preview_pointer(
        session: &Entity<Self>,
        point: Point,
        owns_pointer: bool,
        cx: &mut App,
    ) {
        let inbox = session.read(cx).inbox_host.clone();
        if inbox.read(cx).has_pointer_target() {
            cx.defer(move |cx| {
                inbox.update(cx, |inbox, cx| inbox.refresh_pointer(point, cx));
            });
        }
        let host = session.read(cx).tab_preview_host.clone();
        if !host.read(cx).has_pointer_target() {
            return;
        }
        cx.defer(move |cx| {
            host.update(cx, |host, cx| host.refresh_pointer(point, owns_pointer, cx));
        });
    }

    /// Dismisses any open/pending tab hover preview.
    pub fn dismiss_tab_preview(&self, suppress_reopen: bool, cx: &mut Context<Self>) {
        let card = self.tab_preview_host.clone();
        let inbox = self.inbox_host.clone();
        cx.defer(move |cx| {
            card.update(cx, |card, cx| card.dismiss(suppress_reopen, cx));
            inbox.update(cx, InboxHost::dismiss);
        });
    }

    /// Updates the tab hover card's logarithmic show delay.
    pub fn set_tab_preview_delay(
        &self,
        width: f32,
        minimum: f32,
        standard: f32,
        cx: &mut Context<Self>,
    ) {
        let host = self.tab_preview_host.clone();
        cx.defer(move |cx| {
            host.update(cx, |host, _| host.set_show_delay(width, minimum, standard));
        });
    }

    /// Whether the Ctrl+Tab switcher is currently open or owns input.
    #[must_use]
    pub fn tab_switcher_open(&self, cx: &App) -> bool {
        self.store.tab_switcher().open || self.tab_switcher_host.read(cx).is_open()
    }

    /// Column count currently displayed by the Ctrl+Tab switcher.
    #[must_use]
    pub fn tab_switcher_columns(&self, cx: &App) -> usize {
        self.tab_switcher_host.read(cx).columns()
    }

    /// Whether the permission prompt popup currently owns input.
    #[must_use]
    pub fn permission_prompt_open(&self, cx: &App) -> bool {
        self.store.permissions().prompt().is_some()
            || self.permission_prompt_host.read(cx).is_open()
    }

    /// Opens or advances the Ctrl+Tab switcher (`tab_switcher_controller.cpp:78-119`).
    pub fn move_tab_switcher(&mut self, delta: i32, cx: &mut Context<Self>) -> bool {
        if !self.presented {
            return false;
        }
        let open = self.store.tab_switcher().open;
        if !open
            && (self.store.menu().is_some()
                || self.local_folder_menu.is_some()
                || self.store.command_bar_open()
                || self.store.settings().open
                || self.store.themes().editor().is_some()
                || self.store.workspace_editor().open)
        {
            return false;
        }
        self.next_tab_preview_request = self.next_tab_preview_request.wrapping_add(1);
        if self.next_tab_preview_request == 0 {
            self.next_tab_preview_request = 1;
        }
        let next_request = self.next_tab_preview_request;
        let (changes, cancel_request, page_tabs, handled) = if open {
            let (changes, cancel, page) = self.store.move_tab_switcher(delta, next_request);
            (changes, cancel, page, true)
        } else {
            let (changes, page, handled) = self.store.open_tab_switcher(delta, next_request);
            (changes, None, page, handled)
        };
        if !open && handled && page_tabs.is_some() {
            let preview_host = self.tab_preview_host.clone();
            cx.defer(move |cx| {
                preview_host.update(cx, |host, cx| host.dismiss(true, cx));
            });
        }
        self.apply_changes(changes, cx);
        if cancel_request.is_some() || page_tabs.is_some() {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| {
                if let Some(cancel) = cancel_request {
                    browser.cancel_tab_switcher_previews(cancel, cx);
                }
                if let Some(tabs) = page_tabs {
                    browser.request_tab_switcher_previews(next_request, &tabs, cx);
                }
            });
        }
        handled
    }

    /// Accepts the selected (or clicked `index`) tab in the Ctrl+Tab switcher.
    pub fn accept_tab_switcher(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let state = self.store.tab_switcher();
        if !state.open {
            return;
        }
        let selected = index.unwrap_or(state.selected);
        let Some(&tab) = state.tabs.get(selected) else {
            return;
        };
        self.dismiss_tab_switcher(cx);
        if self.store.tabs().find(tab).is_some() {
            self.dispatch(
                kr_core::command::UiCommand::Tabs(kr_core::command::tabs::TabAction::Activate(tab)),
                kr_core::command::CommandOrigin::Shortcut,
                cx,
            );
        }
    }

    /// Dismisses the Ctrl+Tab switcher and cancels any active thumbnail request.
    pub fn dismiss_tab_switcher(&mut self, cx: &mut Context<Self>) {
        let (changes, cancel_request) = self.store.close_tab_switcher();
        self.apply_changes(changes, cx);
        if let Some(request) = cancel_request {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| {
                browser.cancel_tab_switcher_previews(request, cx);
            });
        }
    }

    /// Opens the Task Manager window and notifies the host.
    pub fn show_task_manager(&mut self, cx: &mut Context<Self>) {
        let changes = self.store.open_task_manager();
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.task_manager_visibility_changed(true, cx));
    }

    /// Dismisses the Task Manager window and notifies the host.
    pub fn dismiss_task_manager(&mut self, cx: &mut Context<Self>) {
        let changes = self.store.close_task_manager();
        self.apply_changes(changes, cx);
        if !changes.is_empty() {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.task_manager_visibility_changed(false, cx));
        }
    }

    /// Updates the Task Manager search query.
    pub fn set_task_search(&mut self, query: String, cx: &mut Context<Self>) {
        let changes = self.store.set_task_search(query);
        self.apply_changes(changes, cx);
    }

    /// Updates the Task Manager category filter.
    pub fn set_task_filter(&mut self, filter: TaskFilter, cx: &mut Context<Self>) {
        let changes = self.store.set_task_filter(filter);
        self.apply_changes(changes, cx);
    }

    /// Sorts the Task Manager by `column`.
    pub fn sort_tasks(&mut self, column: TaskColumn, cx: &mut Context<Self>) {
        let changes = self.store.sort_tasks(column);
        self.apply_changes(changes, cx);
    }

    /// Updates the Task Manager selected IDs.
    pub fn select_tasks(&mut self, ids: &[TaskId], cx: &mut Context<Self>) {
        let changes = self.store.select_tasks(ids);
        self.apply_changes(changes, cx);
    }

    /// Sets or clears the Task Manager error message.
    pub fn set_task_error(&mut self, error: String, cx: &mut Context<Self>) {
        let changes = self.store.set_task_error(error);
        self.apply_changes(changes, cx);
    }

    /// Opens the browser's Site settings page for `origin`, or for all sites
    /// when it's empty.
    pub fn open_site_settings(&self, origin: String, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.open_site_settings(&origin, cx));
    }

    /// Whether the compact sidebar reveal should currently be open.
    #[must_use]
    pub fn sidebar_revealed(&self) -> bool {
        self.store.window().sidebar_revealed
            || self.edge_hover.sidebar_edge
            || self.surface_hover.sidebar_edge
            || self.splitter_dragging.get()
            || self.sidebar_menu_keep_open
            || self.rename.keeps_sidebar_open()
            || (self.store.workspace_editor().sidebar_creation.is_some()
                && self.layout.sidebar_visible)
    }

    /// Whether the compact toolbar reveal should currently be open. A
    /// horizontal bar shows only in the active window, and stays while its
    /// address field is in use (`Shell::CurrentLayout`).
    #[must_use]
    pub fn toolbar_revealed(&self) -> bool {
        let revealed = self.store.window().toolbar_revealed
            || self.edge_hover.toolbar_edge
            || self.surface_hover.toolbar_edge
            || self.toolbar_menu_keep_open
            || self.rename.keeps_toolbar_open();
        let window = self.store.window();
        if tab_layout_of(window.prefs().flags) == TabLayout::Vertical {
            return revealed;
        }
        let address = self.store.command_bar();
        // An open extension popup is the active window, over this one.
        (window.window.flags.has(WindowFlag::Active) || self.store.extension_popup().is_some())
            && (revealed || (address.open && address.automatic_focus.is_none()))
    }

    // ---------------------------------------------------------------------
    // Store-backed tab, folder, and split mutations
    // ---------------------------------------------------------------------

    /// Inserts a tab at its browser index and notifies affected entities.
    pub fn insert_tab(
        &mut self,
        index: usize,
        tab: Tab,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.insert_tab(index, tab)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Updates one tab in place while preserving separately published page colour.
    pub fn update_tab(&mut self, tab: Tab, cx: &mut Context<Self>) -> CoreResult<Changes> {
        let changes = self.store.update_tab(tab)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Moves `id` to its final browser `index`.
    pub fn move_tab(
        &mut self,
        id: TabId,
        index: usize,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.move_tab(id, index)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Removes `id` and settles dependent split, preview, and editor state.
    pub fn remove_tab(&mut self, id: TabId, cx: &mut Context<Self>) -> CoreResult<Changes> {
        let changes = self.store.remove_tab(id)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Sets or clears (`None`) the active browser tab.
    pub fn set_active_tab(
        &mut self,
        id: Option<TabId>,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let effects = self.store.set_active_tab(id)?;
        let changes = effects.changes;
        self.apply_changes(changes, cx);
        dispatch_address_effects(self, effects, cx);
        Ok(changes)
    }

    /// Updates one tab's opaque sampled page colour.
    pub fn set_tab_page_color(
        &mut self,
        id: TabId,
        color: Color,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.set_tab_page_color(id, color)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Delivers a tab preview snapshot for the current hover or switcher request.
    pub fn set_tab_preview(
        &mut self,
        request: u32,
        id: TabId,
        data: TabPreviewData,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_tab_preview(request, id, data);
        self.apply_changes(changes, cx);
        changes
    }

    /// Seeds the initial folder catalog in [`Store`].
    pub fn set_folders(
        &mut self,
        folders: Vec<Folder>,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.set_folders(folders)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Incrementally upserts one folder in [`Store`].
    pub fn upsert_folder(&mut self, folder: Folder, cx: &mut Context<Self>) -> CoreResult<Changes> {
        let changes = self.store.upsert_folder(folder)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Incrementally removes one folder from [`Store`].
    pub fn remove_folder(&mut self, id: FolderId, cx: &mut Context<Self>) -> CoreResult<Changes> {
        let changes = self.store.remove_folder(id)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Upserts one browser split group in [`Store`].
    pub fn upsert_split_group(
        &mut self,
        group: SplitGroup,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.upsert_split_group(group)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Removes one browser split group from [`Store`].
    pub fn remove_split_group(
        &mut self,
        id: SplitGroupId,
        revision: u64,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.remove_split_group(id, revision)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    // ---------------------------------------------------------------------
    // Store-backed window, layout, theme, nav, spaces, and direction mutations
    // ---------------------------------------------------------------------

    /// Applies browser-owned window bounds, scale, and activation flags.
    ///
    /// Runs `WindowUpdate::refresh_downloads` outside the `Store` borrow.
    pub fn set_window_state(&mut self, state: WindowState, cx: &mut Context<Self>) -> WindowUpdate {
        let update = self.store.set_window_state(state);
        self.apply_changes(update.changes, cx);
        if update.refresh_downloads {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.refresh_downloads(cx));
        }
        update
    }

    /// Updates browser-owned layout preferences (tab layout, toolbar layout,
    /// sidebar side/width, compact mode, margins, seamless toolbar).
    pub fn set_layout_prefs(&mut self, prefs: LayoutPrefs, cx: &mut Context<Self>) -> Changes {
        let prev_flags = self.store.window().prefs().flags;
        let changes = self.store.set_layout_prefs(prefs);
        if changes.has(Dirty::Layout) && prev_flags != self.store.window().prefs().flags {
            self.edge_hover = EdgeHoverState::default();
            self.surface_hover = EdgeHoverState::default();
        }
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates native titlebar metrics reserved by the window frame in [`Store`].
    pub fn set_native_titlebar(
        &mut self,
        metrics: NativeTitleBarMetrics,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_native_titlebar(metrics);
        self.apply_changes(changes, cx);
        changes
    }

    /// Returns this shell's cached theme, including outside window callbacks.
    #[must_use]
    pub fn resolved_theme<'a>(&self, cx: &'a App) -> &'a Theme {
        kr_ui::theme_for_window(Some(self.theme_owner), cx)
    }

    fn sync_window_theme(&mut self, cx: &mut Context<Self>) {
        let next = ThemeSurfaceKey::resolve(self, self.host_theme, cx);
        if self.last_theme_surface.as_ref() != Some(&next) {
            let theme = next.theme();
            self.last_theme_surface = Some(next);
            kr_ui::set_window_theme(self.theme_owner, theme, cx);
            let host = Rc::clone(&self.host);
            let owner = self.theme_owner;
            cx.defer(move |cx| host.sync_theme_backdrops(owner, cx));
            self.publish_dialog_style(cx);
        }
    }

    /// Updates the host theme snapshot (appearance, incognito, high contrast, accent).
    pub fn set_theme(&mut self, theme: CoreTheme, cx: &mut Context<Self>) -> Changes {
        self.host_theme = true;
        let privacy_changed = self.store.window().theme.incognito != theme.incognito;
        let changes = self.store.set_theme(theme);
        if privacy_changed {
            self.reconcile_plugins(cx);
        }
        self.sync_window_theme(cx);
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates the host's text-direction override.
    pub fn set_text_direction(&mut self, right_to_left: bool, cx: &mut Context<Self>) -> Changes {
        let changes = self.store.set_text_direction(right_to_left);
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates active page navigation, loading, security, and address text.
    pub fn set_nav_state(&mut self, nav: NavState, cx: &mut Context<Self>) -> Changes {
        if *self.store.navigation().nav() == nav {
            return Changes::EMPTY;
        }
        let changes = self.store.set_nav(nav);
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates active page load progress in [`Store`].
    pub fn set_load_progress(
        &mut self,
        sample: LoadProgressUpdate,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.set_load_progress(sample)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Closes the search bar after a press outside it
    /// (`shell_view.cpp:2637-2644`).
    pub fn dismiss_address(&mut self, cx: &mut Context<Self>) {
        if !self.store().command_bar().open {
            return;
        }
        let effects = self.store_mut().dismiss_address();
        self.apply_address_changes(effects.changes, cx);
        dispatch_address_effects(self, effects, cx);
    }

    /// Dismisses only the address field's editing menu.
    pub fn dismiss_address_edit_menu(&self, cx: &mut Context<Self>) {
        let command_bar = self.command_bar.clone();
        cx.defer(move |cx| {
            command_bar.update(cx, |host, cx| host.dismiss_edit_menu(cx));
        });
    }

    /// Opens or defers the address bar (`shell.cpp:360-394`).
    pub fn focus_address(&mut self, select_all: bool, cx: &mut Context<Self>) {
        run_focus_address(self, select_all, cx);
    }

    /// Opens the address editor with its normal URL selection and queues a pointer menu.
    pub fn focus_address_edit_menu(
        &mut self,
        position: Rect,
        eligible: impl FnOnce() -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        self.focus_address(true, cx);
        let bar = self.store.command_bar();
        self.address_edit_request = bar.open.then(|| crate::command_bar::AddressEditRequest {
            position,
            serial: bar.open_serial,
            tab: self.store.tabs().active(),
            interaction: self.input_generation,
            eligible: Box::new(eligible),
        });
    }

    pub(crate) fn take_address_edit_point(&mut self, serial: u32) -> Option<Rect> {
        if self.address_edit_request.as_ref()?.serial != serial {
            return None;
        }
        let pending = self.address_edit_request.take()?;
        (self.presented
            && self.store.command_bar().open
            && self.store.command_bar().open_serial == serial
            && self.store.tabs().active() == pending.tab
            && self.input_generation == pending.interaction
            && (pending.eligible)())
        .then_some(pending.position)
    }

    /// Opens the floating launcher search bar or falls back to new tab (`shell.cpp:522-546`).
    pub fn open_launcher(&mut self, cx: &mut Context<Self>) {
        run_open_launcher(self, None, cx);
    }

    /// Supplies autocomplete suggestions for an active command-bar query.
    pub fn set_suggestions(
        &mut self,
        request: NonZeroU32,
        rows: Vec<Suggestion>,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_suggestions(request, rows);
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates the workspace list and active space id in [`Store`].
    pub fn set_spaces(
        &mut self,
        spaces: Vec<Space>,
        active: Option<SpaceId>,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_spaces(spaces, active);
        self.apply_changes(changes, cx);
        changes
    }

    /// Updates the active space id while preserving the current workspace list.
    pub fn set_active_space(&mut self, active: Option<SpaceId>, cx: &mut Context<Self>) -> Changes {
        let spaces = self.store.workspaces().spaces().to_vec();
        self.set_spaces(spaces, active, cx)
    }

    /// Applies host profile choices and space-to-profile mappings.
    pub fn set_space_profiles(
        &mut self,
        choices: Vec<ProfileChoice>,
        profiles: Vec<SpaceProfile>,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_space_profiles(choices, profiles);
        self.apply_changes(changes, cx);
        changes
    }

    /// Opens the workspace editor dialog or inline sidebar space creation drawer
    /// (`workspace_controller.cpp:133-175`).
    pub fn show_workspace_editor(&mut self, space: Option<SpaceId>, cx: &mut Context<Self>) {
        if !self.presented || self.store.onboarding().open || !self.browser.can_edit_workspaces() {
            return;
        }
        if space.is_none()
            && (self.store.workspace_editor().sidebar_creation.is_some()
                || self.store.workspace_editor().pending_space_draft.is_some())
        {
            return;
        }
        let Some(value) = space
            .and_then(|id| self.store.workspaces().find(id).cloned())
            .or_else(|| {
                (space.is_none()).then(|| Space {
                    color: self.store.window().theme.accent,
                    ..Space::default()
                })
            })
        else {
            return;
        };
        let can_remove = space.is_some()
            && self.browser.can_edit_workspaces()
            && self.store.workspaces().spaces().len() > 1
            && self.store.workspaces().spaces().first().and_then(|s| s.id) != space;
        let use_sidebar = self.store.use_sidebar_space_creation(space);

        if self.store.workspace_editor().sidebar_creation.is_some() {
            self.dismiss_workspace_editor_from_view(false, cx);
        }
        self.finish_theme_editor(cx);
        self.dismiss_boost_editor(cx);
        if self.store.settings().open {
            self.close_settings(cx);
        }
        self.container_default = None;
        let interaction = self.bump_input_generation();
        let native_interaction = self.host.interaction_generation();
        if use_sidebar && self.browser.can_draft_space() {
            self.next_space_draft_request = self.next_space_draft_request.wrapping_add(1);
            if self.next_space_draft_request == 0 {
                self.next_space_draft_request = 1;
            }
            let Some(request) = std::num::NonZeroU64::new(self.next_space_draft_request) else {
                return;
            };
            self.store.set_pending_space_draft(Some(PendingSpaceDraft {
                request,
                interaction: Some(interaction),
                native_interaction,
            }));
            let mut seed = value;
            seed.name = kr_i18n::t!("space-creation-seed").to_string();
            let browser = Rc::clone(&self.browser);
            let weak_self = cx.entity().downgrade();
            cx.defer(move |cx| {
                if !browser.begin_space_draft(request, &seed, cx)
                    && let Some(session) = weak_self.upgrade()
                {
                    session.update(cx, |s, _| {
                        let _ = s.store.take_pending_space_draft(request);
                    });
                }
            });
            return;
        }

        let sidebar_creation = use_sidebar.then_some(SpaceCreationState {
            interaction,
            native_interaction,
        });
        let update = self
            .store
            .open_workspace_editor(value, can_remove, None, sidebar_creation);
        if !use_sidebar {
            self.ensure_appearance_host(cx);
        }
        self.apply_menu_update(update, cx);
        if let Some(space) = space {
            let profile = self
                .store
                .workspaces()
                .find_profile(space)
                .and_then(|profile| profile.profile)
                .or_else(|| self.store.containers().primary_profile);
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| {
                browser.request_default_container(space, cx);
                if let Some(profile) = profile {
                    browser.request_container_catalog(profile, cx);
                }
            });
        }
    }

    /// Completes a host-backed draft space created by [`Self::show_workspace_editor`]
    /// (`space_creation_controller.cpp:52-84`).
    pub fn space_draft_ready(
        &mut self,
        request: std::num::NonZeroU64,
        space: Option<SpaceId>,
        succeeded: bool,
        cx: &mut Context<Self>,
    ) {
        let pending = self.store.take_pending_space_draft(request);
        let native_interaction = self.host.interaction_generation();
        let current = pending.is_some_and(|pending| {
            pending.interaction == Some(self.input_generation)
                && pending.native_interaction == native_interaction
        });
        let Some(space) = space else {
            return;
        };
        let draft = self.store.workspaces().find(space).cloned();
        if !succeeded
            || !current
            || draft.is_none()
            || self.store.workspaces().active() != Some(space)
            || !self.presented
        {
            if succeeded {
                let browser = Rc::clone(&self.browser);
                cx.defer(move |cx| {
                    let _ = browser.finish_space_draft(space, false, cx);
                });
            }
            return;
        }
        let Some(draft) = draft else {
            return;
        };
        let interaction = self.input_generation;
        let update = self.store.open_workspace_editor(
            draft,
            false,
            None,
            Some(SpaceCreationState {
                interaction,
                native_interaction,
            }),
        );
        self.ensure_appearance_host(cx);
        self.apply_menu_update(update, cx);
        let profile = self.store.containers().primary_profile.or_else(|| {
            self.store
                .workspaces()
                .find_profile(space)
                .and_then(|p| p.profile)
        });
        if let Some(pid) = profile {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.request_container_catalog(pid, cx));
        }
    }

    /// Opens the tab-icon editor modal for `tab` (`workspace_controller.cpp:38-55`).
    pub fn show_tab_icon_editor(&mut self, tab: TabId, glyph: &str, cx: &mut Context<Self>) {
        if !self.presented
            || self.store.onboarding().open
            || !self.browser.can_set_tab_icon()
            || self.store.tabs().find(tab).is_none()
        {
            return;
        }
        if self.store.workspace_editor().sidebar_creation.is_some()
            || self.store.workspace_editor().pending_space_draft.is_some()
        {
            self.dismiss_workspace_editor_from_view(false, cx);
        }
        self.finish_theme_editor(cx);
        self.dismiss_boost_editor(cx);
        if self.store.settings().open {
            self.close_settings(cx);
        }
        let _ = self.bump_input_generation();
        self.container_default = None;
        let update = self.store.open_workspace_editor(
            Space {
                name: "Icon".to_owned(),
                glyph: glyph.to_owned(),
                ..Space::default()
            },
            true,
            Some(tab),
            None,
        );
        self.ensure_appearance_host(cx);
        self.apply_menu_update(update, cx);
    }

    /// Updates the accent preview colour for an open sidebar creation form.
    pub fn set_space_creation_accent(&mut self, accent: Color, cx: &mut Context<Self>) {
        let changes = self.store.set_space_creation_accent(accent);
        self.apply_changes(changes, cx);
    }

    /// Dismisses the workspace editor or sidebar creation form and cleans up any draft.
    pub(crate) fn dismiss_workspace_editor_from_view(
        &mut self,
        eligible_focus_return: bool,
        cx: &mut Context<Self>,
    ) {
        self.store.cancel_pending_space_draft();
        let draft = self
            .store
            .workspace_editor()
            .sidebar_creation
            .and_then(|_| self.store.workspace_editor().value.id);
        let committed = draft.is_some() && self.committed_space_draft.take() == draft;
        if draft.is_some()
            && self
                .store
                .theme_editor()
                .is_some_and(|editor| editor.space == draft)
        {
            self.finish_theme_editor(cx);
        }
        let changes = self.store.close_workspace_editor();
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        let generation = self.input_generation;
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            if let Some(id) = draft
                && !committed
            {
                let _ = browser.finish_space_draft(id, false, cx);
            }
            if eligible_focus_return
                && session.upgrade().is_some_and(|session| {
                    let session = session.read(cx);
                    session.presented
                        && session.input_generation == generation
                        && session.host.interaction_generation().is_none()
                })
            {
                browser.focus_page(cx);
            }
        });
    }

    pub(crate) fn finish_sidebar_draft(
        &mut self,
        serial: u32,
        committed: SpaceId,
        cx: &mut Context<Self>,
    ) {
        if self.store.workspace_editor().serial == serial {
            self.committed_space_draft = Some(committed);
            self.dismiss_workspace_editor_from_view(true, cx);
        }
    }

    /// Cancels an inline creation draft on an outside native press.
    pub fn cancel_space_creation_from_host(&mut self, cx: &mut Context<Self>) {
        if self.store.workspace_editor().sidebar_creation.is_some() {
            self.dismiss_workspace_editor_from_view(false, cx);
        } else {
            self.store.cancel_pending_space_draft();
        }
    }

    /// Publishes one profile's container catalog in [`Store`].
    pub fn set_container_catalog(
        &mut self,
        profile: ProfileId,
        catalog: ContainerCatalog,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.set_container_catalog(profile, catalog)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Applies one incremental container catalog edit in [`Store`].
    pub fn edit_container_catalog(
        &mut self,
        profile: ProfileId,
        edit: ContainerEdit,
        value: Container,
        index: usize,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self
            .store
            .edit_container_catalog(profile, edit, value, index)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Binds or clears (`""`) a tab's container in [`Store`].
    pub fn bind_tab_container(
        &mut self,
        tab: TabId,
        profile: ProfileId,
        id: String,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.bind_tab_container(tab, profile, id);
        self.apply_changes(changes, cx);
        changes
    }

    /// Sets or clears (`""`) a workspace's default container in [`Store`].
    pub fn set_space_default_container(
        &mut self,
        space: SpaceId,
        profile: ProfileId,
        id: String,
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.set_space_default_container(space, profile, id);
        self.apply_changes(changes, cx);
        changes
    }

    /// Publishes a site permission prompt in [`Store`].
    pub fn show_permission_prompt(
        &mut self,
        prompt: PermissionPrompt,
        cx: &mut Context<Self>,
    ) -> CoreResult {
        let update = self.store.show_permission_prompt(prompt)?;
        self.apply_menu_update(update, cx);
        Ok(())
    }

    /// Dismisses a matching site permission prompt in [`Store`].
    pub fn dismiss_permission_prompt(&mut self, id: u64, cx: &mut Context<Self>) {
        let changes = self.store.dismiss_permission_prompt(id);
        self.apply_changes(changes, cx);
    }

    /// Publishes quick-window metadata (`SetQuickWindowInfo`).
    pub fn set_quick_window(&mut self, info: QuickWindowInfo, cx: &mut Context<Self>) -> Changes {
        let changes = self.store.set_quick_window(info);
        self.apply_changes(changes, cx);
        changes
    }

    /// Publishes one workspace theme in [`Store`] and updates backdrop surfaces.
    pub fn set_workspace_theme(
        &mut self,
        space: Option<SpaceId>,
        theme: WorkspaceTheme,
        cx: &mut Context<Self>,
    ) -> CoreResult<Changes> {
        let changes = self.store.set_workspace_theme(space, theme)?;
        self.apply_changes(changes, cx);
        Ok(changes)
    }

    /// Refreshes workspace backdrop rasters and layout after an external
    /// platform theme or customization change (e.g., High Contrast or shadows).
    pub fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        let changes = self.store.set_window_transparency(system_transparency(cx));
        self.apply_changes(changes | Dirty::Theme.into() | Dirty::Layout.into(), cx);
    }

    // ---------------------------------------------------------------------
    // Store-backed image mutations
    // ---------------------------------------------------------------------

    /// Publishes or updates a decoded browser image before records reference it.
    pub fn put_image(
        &mut self,
        id: ImageId,
        width: usize,
        height: usize,
        stride: usize,
        pixels: &[u8],
        cx: &mut Context<Self>,
    ) -> Changes {
        let changes = self.store.put_image(id, width, height, stride, pixels);
        self.apply_changes(changes, cx);
        changes
    }

    /// Releases a decoded browser image after records stop referencing it.
    pub fn drop_image(&mut self, id: ImageId, cx: &mut Context<Self>) -> Changes {
        let changes = self.store.drop_image(id);
        self.apply_changes(changes, cx);
        changes
    }

    // ---------------------------------------------------------------------
    // Store-backed menu & presentation mutations
    // ---------------------------------------------------------------------

    /// Marks this shell presented or hidden on its native frame, retiring open
    /// menus and transients on hide.
    pub fn set_presented(&mut self, presented: bool, cx: &mut Context<Self>) -> MenuUpdate {
        let changed = self.presented != presented;
        self.presented = presented;
        if changed {
            self.reconcile_plugins(cx);
        }
        if !presented {
            self.end_browser_requests(cx);
            self.stop_dictation(cx);
            self.cancel_inline_rename(cx);
            self.container_default = None;
        }
        if changed && !presented {
            self.stop_workspace_swipe(cx);
        }
        let folder_cleared = !presented && self.local_folder_menu.take().is_some();
        let update = self.store.set_presented(presented);
        self.apply_menu_update(update, cx);
        if folder_cleared {
            self.sync_menu_reveal_lock(cx);
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }
        if changed {
            self.command_bar_signal.update(cx, |_, cx| cx.notify());
            self.multi_page_signal.update(cx, |_, cx| cx.notify());
            self.quick_window_signal.update(cx, |_, cx| cx.notify());
            self.follow_program_bar(cx);
            // Playback notes follow presentation (`MediaStack::SetPresented`).
            self.library_signal.update(cx, |_, cx| cx.notify());
        }
        update
    }

    /// Registers a menu anchor in [`Store`] and requests its tree from the host.
    pub fn request_menu(
        &mut self,
        kind: MenuKind,
        target: u64,
        anchor: Rect,
        full_context: bool,
        cx: &mut Context<Self>,
    ) -> MenuUpdate {
        if kind == MenuKind::NewTabContainers
            && let Some(update) = self.show_container_menu(anchor, cx)
        {
            return update;
        }
        let update = self.store.request_menu(kind, target, anchor, full_context);
        if !self.plugins.active.is_empty() {
            self.plugin_menu_opened(kind, cx);
        }
        let folder_cleared = self.local_folder_menu.take().is_some();
        self.apply_menu_update(update, cx);
        if folder_cleared {
            self.sync_menu_reveal_lock(cx);
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }
        update
    }

    /// Returns the currently active local folder menu request, if any.
    #[must_use]
    pub(crate) const fn local_folder_menu(&self) -> Option<LocalFolderMenuRequest> {
        self.local_folder_menu
    }

    /// Opens the local folder context menu for `folder` (`tab_list_folders.cpp:239-444`),
    /// dismissing any active browser menu or modal editor first.
    pub(crate) fn request_folder_menu(
        &mut self,
        folder: FolderId,
        anchor: Rect,
        icon_anchor: Rect,
        cx: &mut Context<Self>,
    ) {
        if !self.presented || self.store.folders().find(folder).is_none() {
            return;
        }
        if let Some(open) = self.store.menu() {
            let update = self.store.dismiss_menu(open.request.id);
            self.apply_menu_update(update, cx);
        }
        let mut serial = self.folder_menu_serial.wrapping_add(1);
        if serial == 0 {
            serial = 1;
        }
        self.folder_menu_serial = serial;
        self.local_folder_menu = Some(LocalFolderMenuRequest {
            folder_id: folder,
            anchor,
            icon_anchor,
            serial,
        });
        self.sync_menu_reveal_lock(cx);
        self.menu_signal.update(cx, |_, cx| cx.notify());
    }

    /// Returns the active folder menu identity for native outside-press routing.
    #[must_use]
    pub fn folder_menu_serial(&self) -> Option<u32> {
        self.local_folder_menu.map(|menu| menu.serial)
    }

    /// Dismisses the local folder menu selected by the host's outside press.
    pub fn dismiss_folder_menu_from_host(&mut self, serial: u32, cx: &mut Context<Self>) {
        self.dismiss_folder_menu(Some(serial), cx);
    }

    /// Dismisses the active local folder context menu when `serial` matches
    /// (or unconditionally when `None`).
    pub(crate) fn dismiss_folder_menu(&mut self, serial: Option<u32>, cx: &mut Context<Self>) {
        let should_clear = match (self.local_folder_menu, serial) {
            (Some(req), Some(expected)) => req.serial == expected,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if !should_clear {
            return;
        }
        self.local_folder_menu = None;
        self.sync_menu_reveal_lock(cx);
        self.menu_signal.update(cx, |_, cx| cx.notify());
    }

    /// Accepts a browser menu snapshot only when it matches the live interaction.
    pub fn show_menu(
        &mut self,
        id: NonZeroU32,
        tree: MenuTree,
        cx: &mut Context<Self>,
    ) -> MenuUpdate {
        let tree = if self.is_new_tab_menu(id) {
            self.build_new_tab_menu(tree)
        } else {
            tree
        };
        let update = self.store.show_menu(id, tree);
        self.apply_menu_update(update, cx);
        update
    }

    /// Retires a matching menu interaction before native close or host callbacks.
    pub fn dismiss_menu(&mut self, id: NonZeroU32, cx: &mut Context<Self>) -> MenuUpdate {
        let update = self.store.dismiss_menu(id);
        self.apply_menu_update(update, cx);
        update
    }

    /// Dispatches a menu command for the currently open menu interaction.
    pub fn invoke_menu_command(&self, id: NonZeroU32, command_id: i32, cx: &mut Context<Self>) {
        if self.is_new_tab_menu(id) && self.invoke_new_tab_menu(command_id, cx) {
            return;
        }
        match self.store.menu().filter(|open| open.request.id == id) {
            Some(open) if open.request.kind == MenuKind::Inbox => {
                self.invoke_inbox_menu(command_id, cx);
                return;
            }
            Some(open) if open.request.kind == MenuKind::NewTabContainers => {
                self.invoke_container_menu(command_id, cx);
                return;
            }
            _ => {}
        }
        if self.store.menu().is_some_and(|open| open.request.id == id) {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.menu_command(id, command_id, cx));
        }
    }

    // ---------------------------------------------------------------------
    // Store-backed drag, split, URL drop, and workspace swipe orchestration
    // ---------------------------------------------------------------------

    /// Classifies a hovered split drop target against [`Store`] (`shell.cpp`).
    #[must_use]
    pub fn split_drop_at(&self, dragged: TabId, target: TabId) -> SplitDrop {
        let can_multi_page = self.browser.multi_page_capabilities().splits;
        self.store.split_drop_at(dragged, target, can_multi_page)
    }

    /// Plans and dispatches a tab drop (sidebar, horizontal strip, or
    /// Essentials) through `Store::plan_tab_drop` -> `folder_command` ->
    /// `set_tab_flags` -> `Store::finish_tab_drop` -> `move_tab`
    /// (`shell.cpp:498-519`).
    ///
    /// Never mutates `Store` speculatively; `Store` updates only when the host
    /// echoes back.
    pub fn drop_tab(&mut self, request: TabDrop, cx: &mut Context<Self>) {
        let can_folders = self.browser.can_folders();
        let (changes, plan) = self.store.plan_tab_drop(request, can_folders);
        self.apply_changes(changes, cx);
        let Some(plan) = plan else {
            return;
        };
        let brought_over = self.store.drop_changes_space(plan.tab);
        let browser = Rc::clone(&self.browser);
        let weak_self = cx.entity().downgrade();
        cx.defer(move |cx| {
            if let Some(folder_cmd) = plan.folder {
                drop(browser.folder_command(&folder_cmd, cx));
            }
            if !plan.flags.mask.is_empty() {
                browser.set_tab_flags(plan.tab, plan.flags.mask, plan.flags.values, cx);
            }
            let tab_move = weak_self
                .upgrade()
                .and_then(|session| session.read(cx).store().finish_tab_drop(plan));
            if let Some(mv) = tab_move {
                browser.move_tab(mv.tab, mv.space, mv.index, cx);
            }
            if brought_over {
                browser.activate_tab(plan.tab, cx);
            }
        });
    }

    /// Drops a tab directly onto a folder (`Store::tab_folder_drop`).
    pub fn drop_tab_to_folder(&mut self, tab: TabId, folder: FolderId, cx: &mut Context<Self>) {
        self.drop_tab_to_folder_at(tab, folder, None, cx);
    }

    /// Drops a tab into a folder at `child_index` among its subfolders and
    /// own tabs, or at the browser's placement for `None`.
    pub fn drop_tab_to_folder_at(
        &mut self,
        tab: TabId,
        folder: FolderId,
        child_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some((changes, cmd)) = self.store.tab_folder_drop(tab, folder, child_index) else {
            return;
        };
        self.apply_changes(changes, cx);
        let brought_over = self.store.drop_changes_space(tab);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            let moved = browser.folder_command(&cmd, cx);
            if brought_over && moved.is_ok() {
                browser.activate_tab(tab, cx);
            }
        });
    }

    /// Drops a folder onto another folder or sibling index (`Store::folder_reorder_drop`).
    pub fn drop_folder_reorder(
        &mut self,
        folder: FolderId,
        parent: Option<FolderId>,
        index: usize,
        child_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some((changes, cmd)) =
            self.store
                .folder_reorder_drop(folder, parent, index, child_index)
        else {
            return;
        };
        self.apply_changes(changes, cx);
        self.dispatch(
            kr_core::command::UiCommand::Folders(cmd),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }

    /// Drops `dragged` beside `target` to create or insert into a split group.
    pub fn drop_tab_to_split(
        &self,
        dragged: TabId,
        target: TabId,
        side: SplitSide,
        cx: &mut Context<Self>,
    ) {
        let can_multi_page = self.browser.multi_page_capabilities().splits;
        let Some(split_cmd) = self
            .store
            .drop_tab_to_split(dragged, target, side, can_multi_page)
        else {
            return;
        };
        let activate_on_success = matches!(
            split_cmd,
            SplitDropCommand::Edit {
                activate_on_success: true,
                ..
            }
        );
        let cmd = MultiPageCommand::from(split_cmd);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if browser.multi_page_command(&cmd, cx).is_ok() && activate_on_success {
                browser.activate_tab(dragged, cx);
            }
        });
    }

    /// Detaches a dragged split pane first; runs `after_detach` only if the
    /// browser accepted the detach (`tab_list_drag.cpp:319-321`).
    pub fn detach_split_pane_then(
        &self,
        pane: TabId,
        after_detach: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(split_cmd) = self.store.detach_split_pane_for_drop(pane) else {
            return;
        };
        let cmd = MultiPageCommand::from(split_cmd);
        let browser = Rc::clone(&self.browser);
        let weak_self = cx.entity().downgrade();
        cx.defer(move |cx| {
            if browser.multi_page_command(&cmd, cx).is_ok()
                && let Some(session) = weak_self.upgrade()
            {
                session.update(cx, after_detach);
            }
        });
    }

    /// Whether the sidebar is on screen to be swiped. One that is already
    /// sliding away starts nothing.
    pub(crate) fn can_swipe_spaces(&self) -> bool {
        self.presented
            && self.layout.sidebar_visible
            && self.layout_prefs().flags.has(LayoutFlag::WorkspaceSwipe)
    }

    /// Lets go of a swipe as its sidebar leaves the screen. The rest of the
    /// gesture goes to a window that no longer draws, so its end never arrives.
    fn stop_workspace_swipe(&mut self, cx: &mut Context<Self>) {
        let cancel = WorkspaceSwipeInput {
            phase: WorkspaceSwipePhase::Cancel,
            ..WorkspaceSwipeInput::default()
        };
        let _library = self.swipe_library(cancel, 0.0, cx);
        let _swipe = self.store.workspace_swipe(cancel, false, None);
        self.release_swipe_backdrop(cx);
        let sidebar = self.sidebar.downgrade();
        cx.defer(move |cx| drop(sidebar.update(cx, SidebarChrome::stop_swipe)));
    }

    /// Routes a workspace swipe update through [`Store::workspace_swipe`].
    ///
    /// Returns whether the gesture consumed the input event.
    pub fn handle_workspace_swipe(
        &mut self,
        input: WorkspaceSwipeInput,
        strip_width: f32,
        cx: &mut Context<Self>,
    ) -> kr_core::state::store::WorkspaceSwipe {
        if self.swipe_library(input, strip_width, cx) {
            // The gesture belongs to the Library, so it switches no Space.
            let cancel = WorkspaceSwipeInput {
                phase: WorkspaceSwipePhase::Cancel,
                ..input
            };
            let swipe = self.store.workspace_swipe(cancel, false, None);
            self.apply_changes(swipe.changes, cx);
            self.release_swipe_backdrop(cx);
            return kr_core::state::store::WorkspaceSwipe {
                consume: true,
                ..Default::default()
            };
        }
        let can_switch = self.browser.can_switch_space();
        let add_width =
            (self.browser.can_edit_workspaces() && self.presented).then_some(strip_width);
        let swipe = self.store.workspace_swipe(input, can_switch, add_width);
        self.apply_changes(swipe.changes, cx);
        if let Some(space) = swipe.switch_to {
            if self.workspace_swipe_backdrop.is_active() {
                self.workspace_swipe_backdrop.commit(space, cx);
                self.notify_backdrop_surfaces(cx);
            }
            self.dispatch(
                kr_core::command::UiCommand::Spaces(kr_core::command::spaces::SpaceAction::Select(
                    space,
                )),
                kr_core::command::CommandOrigin::User,
                cx,
            );
        }
        if matches!(
            input.phase,
            WorkspaceSwipePhase::End | WorkspaceSwipePhase::Cancel
        ) {
            self.release_swipe_backdrop(cx);
        }
        if swipe.create {
            self.show_workspace_editor(None, cx);
        }
        swipe
    }

    /// Fades the neighbouring workspace backdrop in with the sidebar strip's
    /// swipe offset (`offset / strip width`). `offset` is `None` when no
    /// gesture is tracking; `consumed` says whether the gesture still owns the
    /// input. Control ink keeps the active theme until the switch publishes.
    pub(crate) fn preview_workspace_swipe(
        &mut self,
        offset: Option<f32>,
        consumed: bool,
        strip_width: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(offset) = offset else {
            return;
        };
        if self.workspace_swipe_backdrop.is_committed() {
            return;
        }
        let theme = self.resolved_theme(cx);
        let allowed = consumed
            && theme.animations_enabled(cx)
            && !theme.system.high_contrast
            && strip_width.is_finite()
            && strip_width > 0.0
            && offset.is_finite();
        if !allowed {
            self.release_swipe_backdrop(cx);
            return;
        }
        let target = {
            let workspaces = self.store.workspaces();
            let spaces = workspaces.spaces();
            let active = workspaces.active();
            spaces
                .iter()
                .position(|space| space.id == active)
                .filter(|_| spaces.len() > 1 && offset.abs() >= 0.5)
                .and_then(|index| {
                    // The strip moves against the finger: a negative offset
                    // reveals the next space.
                    let step = if offset < 0.0 { 1 } else { spaces.len() - 1 };
                    spaces.get((index + step) % spaces.len())?.id
                })
        };
        let Some(target) = target else {
            self.release_swipe_backdrop(cx);
            return;
        };
        let gradient = self.space_gradient(Some(target), cx);
        let texture = self
            .store
            .themes()
            .theme_for(Some(target), self.store.onboarding())
            .map_or(0.0, |theme| theme.texture);
        let fraction = (offset.abs() / strip_width).clamp(0.0, 1.0);
        if self
            .workspace_swipe_backdrop
            .track(target, gradient, texture, fraction, cx)
        {
            self.sync_swipe_backdrop(cx);
            self.notify_backdrop_surfaces(cx);
        }
    }

    fn release_swipe_backdrop(&mut self, cx: &mut Context<Self>) {
        if !self.workspace_swipe_backdrop.is_active() {
            return;
        }
        let duration = self
            .resolved_theme(cx)
            .duration(crate::sidebar::workspace_swipe::SNAP_BACK_MS);
        self.workspace_swipe_backdrop.release(duration, cx);
        self.notify_backdrop_surfaces(cx);
    }

    /// Drops a released swipe preview once its fade has finished.
    pub(crate) fn settle_swipe_backdrop(&mut self, cx: &mut Context<Self>) {
        self.workspace_swipe_backdrop.settle(cx);
    }

    /// The swipe preview frame drawn over `surface`'s backdrop, if any.
    pub(crate) fn swipe_layer(&self, surface: ChromeSurface, cx: &App) -> Option<SwipeLayer> {
        let index = match surface {
            ChromeSurface::Sidebar => 0,
            ChromeSurface::Toolbar => 1,
            ChromeSurface::SidebarReveal => 2,
            ChromeSurface::ToolbarReveal => 3,
            ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => {
                return None;
            }
        };
        self.workspace_swipe_backdrop
            .layer(index, Instant::now(), cx)
    }

    fn sync_swipe_backdrop(&self, cx: &mut App) {
        if !self.workspace_swipe_backdrop.is_active() {
            return;
        }
        let window_state = self.window_state();
        let high_contrast = self.resolved_theme(cx).system.high_contrast;
        self.workspace_swipe_backdrop.sync(
            window_state.client,
            self.backdrop_regions(),
            window_state.scale_factor.max(1.0),
            high_contrast,
            cx,
        );
    }

    /// Visible backdrop regions in slot order: docked sidebar, docked
    /// toolbar, sidebar reveal, toolbar reveal.
    fn backdrop_regions(&self) -> [Rect; SLOT_COUNT] {
        let layout = &self.layout;
        let sidebar = self.sidebar_layout();
        let clear = self.docked_chrome_clear;
        let reveal_clear = self.reveal_chrome_clear;
        let caption_bar_active = layout.toolbar_layout == ToolbarLayout::Single
            && !layout.caption_strip.is_empty()
            && !layout.quick;
        let pick = |visible: bool, region: Rect| if visible { region } else { Rect::default() };
        [
            pick(
                sidebar.sidebar_visible && !sidebar.sidebar_overlays && !clear,
                sidebar.sidebar,
            ),
            pick(
                layout.toolbar_visible && !layout.toolbar_overlays && !clear,
                layout.toolbar,
            ),
            pick(
                sidebar.sidebar_visible && sidebar.sidebar_overlays && !reveal_clear,
                sidebar.sidebar,
            ),
            pick(
                !reveal_clear
                    && (layout.toolbar_visible && layout.toolbar_overlays || caption_bar_active),
                if caption_bar_active {
                    layout.caption_strip
                } else {
                    layout.toolbar
                },
            ),
        ]
    }

    /// Repaints only the backdrop layer of each chrome surface.
    fn notify_backdrop_surfaces(&self, cx: &mut App) {
        for backdrop in [
            &self.sidebar_backdrop,
            &self.toolbar_backdrop,
            &self.sidebar_reveal_backdrop,
            &self.toolbar_reveal_backdrop,
        ] {
            backdrop.update(cx, |_, cx| cx.notify());
        }
    }

    /// Routes an external web URL drop through [`Store::url_drop`] and
    /// `Browser::navigate(Disposition::NewTab)`.
    pub fn handle_url_drop(&mut self, url: String, cx: &mut Context<Self>) -> bool {
        let Some(drop_effect) = self.store.url_drop(&url) else {
            return false;
        };
        let disposition = drop_effect.disposition;
        let changes = drop_effect.changes;
        let closed_menu = drop_effect.closed_menu;
        self.apply_changes(changes, cx);
        if closed_menu.is_some() {
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Some(closed_id) = closed_menu {
                browser.menu_closed(closed_id, cx);
            }
            browser.navigate(&url, disposition, cx);
        });
        true
    }

    // ---------------------------------------------------------------------
    // Host-pushed compact hover state
    // ---------------------------------------------------------------------

    /// Updates host-pushed edge-hover trigger state for compact reveals.
    pub fn set_edge_hover(&mut self, hover: EdgeHoverState, cx: &mut Context<Self>) {
        if self.edge_hover == hover {
            return;
        }
        self.edge_hover = hover;
        self.recompute_layout(cx);
    }

    /// Applies compact sidebar and toolbar reveal targets from the embed hover driver.
    pub fn set_reveal_targets(&mut self, sidebar: bool, toolbar: bool, cx: &mut Context<Self>) {
        self.update_store(cx, |store| (store.set_reveal_targets(sidebar, toolbar), ()));
    }

    /// Updates pointer-over state inside revealed floating chrome surfaces.
    pub(crate) fn set_surface_hover(
        &mut self,
        surface: ChromeSurface,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        if self.host.drives_compact_reveals() {
            return;
        }
        let changed = match surface {
            ChromeSurface::SidebarReveal if self.surface_hover.sidebar_edge != hovered => {
                self.surface_hover.sidebar_edge = hovered;
                true
            }
            ChromeSurface::ToolbarReveal if self.surface_hover.toolbar_edge != hovered => {
                self.surface_hover.toolbar_edge = hovered;
                true
            }
            ChromeSurface::Sidebar
            | ChromeSurface::Toolbar
            | ChromeSurface::SidebarReveal
            | ChromeSurface::ToolbarReveal
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => false,
        };
        if changed {
            self.recompute_layout(cx);
        }
    }

    pub(crate) fn sidebar_entity(&self) -> Entity<SidebarChrome> {
        self.sidebar.clone()
    }

    pub(crate) fn splitter_entity(&self) -> Entity<SidebarSplitter> {
        self.splitter.clone()
    }

    pub(crate) fn horizontal_strip_entity(&self) -> Entity<HorizontalTabStrip> {
        self.horizontal_strip.clone()
    }

    /// Whether horizontal tab closing mode is currently locking regular tab widths.
    #[must_use]
    pub fn is_horizontal_closing_active(&self, cx: &App) -> bool {
        self.horizontal_strip.read(cx).is_closing_active()
    }

    /// Forwards a frame-client pointer position (in DIPs) to the horizontal
    /// tab strip closing-mode exit watcher when closing mode is active.
    pub fn on_closing_frame_pointer_move(
        entity: &Entity<Self>,
        frame_pos: GpuiPoint<Pixels>,
        cx: &mut App,
    ) {
        let Some((strip, local)) = ({
            let session = entity.read(cx);
            session
                .horizontal_strip
                .read(cx)
                .is_closing_active()
                .then(|| {
                    let origin = session.caption_controls.borrow().point_to_frame(
                        &session.layout,
                        false,
                        GpuiPoint::default(),
                    );
                    (
                        session.horizontal_strip.clone(),
                        GpuiPoint {
                            x: frame_pos.x - px(origin.x),
                            y: frame_pos.y - px(origin.y),
                        },
                    )
                })
        }) else {
            return;
        };
        strip.update(cx, |strip, cx| strip.on_closing_mouse_move(local, cx));
    }

    pub(crate) fn address_progress_entity(&self) -> Entity<AddressProgressState> {
        self.address_progress.clone()
    }

    pub(crate) fn address_anchor(&self) -> Option<Rect> {
        self.caption_controls.borrow().address_anchor()
    }

    pub(crate) fn parent_offset_in_frame(
        &self,
        parent_id: WindowId,
        layout: &ShellLayout,
        client: Rect,
    ) -> (f32, f32) {
        self.caption_controls
            .borrow()
            .parent_offset_in_frame(parent_id, layout, client)
    }

    /// Latest measured menu button anchors in frame-client DIPs.
    pub(crate) fn menu_anchors(&self) -> MenuAnchors {
        self.caption_controls.borrow().menu_anchors()
    }

    /// Resolves the anchor rectangle in frame-client DIPs for `element`, falling
    /// back to layout chrome bounds before the first prepaint completes.
    pub(crate) fn element_anchor(&self, element: Element) -> Rect {
        let anchors = self.menu_anchors();
        let fallback_toolbar = if self.layout.toolbar_layout == ToolbarLayout::Single {
            self.layout.sidebar
        } else {
            self.layout.toolbar
        };
        match element {
            Element::AppMenu => anchors.app_menu.unwrap_or(fallback_toolbar),
            Element::SecurityChip => anchors.security_chip.unwrap_or(fallback_toolbar),
            Element::Workspace => anchors.workspace.unwrap_or(self.layout.sidebar),
            Element::Create => anchors.create.unwrap_or(self.layout.sidebar),
            Element::Address
            | Element::Back
            | Element::Forward
            | Element::Reload
            | Element::NewTab
            | Element::Sidebar
            | Element::Toolbar
            | Element::SidebarToggle
            | Element::Library
            | Element::CompactMode => self.layout.sidebar,
        }
    }

    /// Converts a surface-local pointer position to a zero-sized point [`Rect`]
    /// in frame-client DIPs (`shell_view.cpp:2472-2476`).
    pub(crate) fn surface_point_to_frame(
        &self,
        sidebar_surface: bool,
        pos: GpuiPoint<Pixels>,
    ) -> Rect {
        self.caption_controls
            .borrow()
            .point_to_frame(&self.layout, sidebar_surface, pos)
    }

    /// Converts surface-local element bounds to frame-client DIPs.
    pub(crate) fn surface_bounds_to_frame(
        &self,
        sidebar_surface: bool,
        bounds: Bounds<Pixels>,
    ) -> Rect {
        self.caption_controls
            .borrow()
            .bounds_to_frame(&self.layout, sidebar_surface, bounds)
    }

    pub(crate) const fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    pub(crate) const fn toolbar_actions(&self) -> &crate::toolbar::ToolbarActions {
        &self.toolbar_actions
    }

    pub(crate) const fn input_generation(&self) -> u64 {
        self.input_generation
    }

    pub(crate) fn bump_input_generation(&mut self) -> u64 {
        self.input_generation = self.input_generation.wrapping_add(1);
        self.input_generation
    }

    pub(crate) fn apply_address_changes(&mut self, changes: Changes, cx: &mut Context<Self>) {
        self.apply_changes(changes, cx);
    }

    /// Subscribes to [`ChromeRootEvent::RevealSettled`] on a mounted reveal
    /// root so caption controls wait until the reveal finishes sliding
    /// (`shell_view.cpp:3892-3926, 4151-4156`).
    pub fn observe_reveal(&mut self, root: &Entity<ChromeRoot>, cx: &mut Context<Self>) {
        if self
            .caption_controls
            .borrow_mut()
            .mark_root_observed(root.entity_id())
        {
            self.subscribe_reveal_root(root, cx);
        }
    }

    pub(crate) fn observe_pending_reveal_roots(&mut self, cx: &mut Context<Self>) {
        self.caption_controls
            .borrow_mut()
            .take_pending_roots(&mut self.pending_reveal_roots);
        if self.pending_reveal_roots.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_reveal_roots);
        for root in &pending {
            self.subscribe_reveal_root(root, cx);
        }
        self.pending_reveal_roots = pending;
        self.pending_reveal_roots.clear();
    }

    fn subscribe_reveal_root(&mut self, root: &Entity<ChromeRoot>, cx: &mut Context<Self>) {
        let surface = root.read(cx).surface();
        if !matches!(
            surface,
            ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal
        ) {
            return;
        }
        let sub = cx.subscribe(root, move |this, _, event: &ChromeRootEvent, cx| {
            if let ChromeRootEvent::RevealSettled { visible } = *event {
                this.on_reveal_settled(surface, visible, cx);
            }
        });
        self.reveal_subscriptions.push(sub);
    }

    fn on_reveal_settled(&mut self, surface: ChromeSurface, visible: bool, cx: &mut Context<Self>) {
        match surface {
            ChromeSurface::SidebarReveal => {
                if visible && self.layout.sidebar_visible && self.layout.sidebar_overlays {
                    if self.sidebar_reveal_state != RevealMeasureState::Settled {
                        self.sidebar_reveal_state = RevealMeasureState::AwaitingSettledPrepaint;
                        self.caption_controls
                            .borrow_mut()
                            .expect_sidebar_settled_prepaint();
                        self.sidebar_signal.update(cx, |_, cx| cx.notify());
                    }
                } else {
                    self.sidebar_reveal_state = RevealMeasureState::Inactive;
                    self.schedule_deferred_caption_publish(cx);
                }
            }
            ChromeSurface::ToolbarReveal => {
                if visible && self.layout.toolbar_visible && self.layout.toolbar_overlays {
                    if self.toolbar_reveal_state != RevealMeasureState::Settled {
                        self.toolbar_reveal_state = RevealMeasureState::AwaitingSettledPrepaint;
                        self.caption_controls
                            .borrow_mut()
                            .expect_toolbar_settled_prepaint();
                        self.toolbar_signal.update(cx, |_, cx| cx.notify());
                        if self.layout.tabs != TabLayout::Vertical {
                            self.horizontal_strip_signal.update(cx, |_, cx| cx.notify());
                        }
                    }
                } else {
                    self.toolbar_reveal_state = RevealMeasureState::Inactive;
                    self.schedule_deferred_caption_publish(cx);
                }
            }
            ChromeSurface::Sidebar
            | ChromeSurface::Toolbar
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => {}
        }
    }

    fn schedule_deferred_caption_publish(&mut self, cx: &mut Context<Self>) {
        if self.caption_defer_scheduled {
            return;
        }
        self.caption_defer_scheduled = true;
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            drop(weak.update(cx, |session, cx| {
                session.caption_defer_scheduled = false;
                session.observe_pending_reveal_roots(cx);
                session.publish_caption_controls(cx);
            }));
        });
    }

    pub(crate) fn publish_caption_controls(&mut self, cx: &mut Context<Self>) {
        let (sidebar_settled_prepaint, toolbar_settled_prepaint, prev_menu_anchors) = {
            let mut collector = self.caption_controls.borrow_mut();
            (
                collector.take_sidebar_settled_prepaint(),
                collector.take_toolbar_settled_prepaint(),
                collector.menu_anchors(),
            )
        };
        if self.sidebar_reveal_state == RevealMeasureState::AwaitingSettledPrepaint
            && sidebar_settled_prepaint
        {
            self.sidebar_reveal_state = RevealMeasureState::Settled;
        }
        if self.toolbar_reveal_state == RevealMeasureState::AwaitingSettledPrepaint
            && toolbar_settled_prepaint
        {
            self.toolbar_reveal_state = RevealMeasureState::Settled;
        }

        let window = self.window_state();
        let outcome = {
            let theme = self.resolved_theme(cx);
            self.caption_controls.borrow_mut().assemble(
                &self.layout,
                window.client,
                window.scale_factor,
                theme,
                self.sidebar_reveal_state,
                self.toolbar_reveal_state,
            )
        };
        match outcome {
            AssembleOutcome::Unchanged => {}
            AssembleOutcome::NotMeasured => {
                self.host.set_window_buttons(WindowButtonTargets::default());
                self.host.set_caption_controls(None);
            }
            AssembleOutcome::Changed => {
                let collector = self.caption_controls.borrow();
                self.host.set_window_buttons(collector.window_buttons());
                self.host.set_caption_controls(Some(collector.assembled()));
            }
        }

        let anchors = self
            .caption_controls
            .borrow_mut()
            .take_host_anchor_changes();
        if !anchors.is_empty() {
            let mut landings = Changes::EMPTY;
            for anchor in &anchors {
                landings |= self.store.set_onboarding_landing(*anchor);
            }
            if !landings.is_empty() {
                self.onboarding_signal.update(cx, |_, cx| cx.notify());
            }
            self.browser.set_anchors(anchors, cx);
        }

        let next_menu_anchors = self.caption_controls.borrow().menu_anchors();
        if prev_menu_anchors != next_menu_anchors
            && let Some(open) = self.store.menu()
            && matches!(
                open.request.kind,
                MenuKind::App
                    | MenuKind::Security
                    | MenuKind::Workspaces
                    | MenuKind::Space
                    | MenuKind::Create
            )
        {
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }
    }

    /// Whether `surface` leaves its backdrop unpainted: docked chrome over the
    /// host's native window material, and chrome that brings its own along.
    #[must_use]
    pub(crate) const fn backdrop_unpainted(&self, surface: ChromeSurface) -> bool {
        match surface {
            ChromeSurface::Sidebar | ChromeSurface::Toolbar => self.docked_chrome_clear,
            ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal => self.reveal_chrome_clear,
            ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => false,
        }
    }

    pub(crate) fn backdrop_entity(&self, surface: ChromeSurface) -> Entity<GradientSurface> {
        match surface {
            ChromeSurface::Sidebar => self.sidebar_backdrop.clone(),
            ChromeSurface::Toolbar => self.toolbar_backdrop.clone(),
            ChromeSurface::SidebarReveal => self.sidebar_reveal_backdrop.clone(),
            ChromeSurface::ToolbarReveal => self.toolbar_reveal_backdrop.clone(),
            ChromeSurface::Library => self.library_backdrop.clone(),
            ChromeSurface::Onboarding => self.onboarding_backdrop.clone(),
            ChromeSurface::StartPage => self.start_page.backdrop.clone(),
            ChromeSurface::Chat(_) => self.chat.backdrop.clone(),
        }
    }

    /// The Space backdrop colour at a client point (`ThemeBackdrop::ColorAt`).
    #[must_use]
    pub fn backdrop_color_at(&self, point: Point, cx: &App) -> Color {
        sample_theme_gradient(&self.active_gradient(cx), self.window_state().client, point)
    }

    pub(crate) fn active_gradient(&self, cx: &App) -> ThemeGradient {
        self.space_gradient(self.store.workspaces().active(), cx)
    }

    /// The backdrop gradient of `space` under the current appearance.
    pub(crate) fn space_gradient(&self, space: Option<SpaceId>, cx: &App) -> ThemeGradient {
        let theme = self.resolved_theme(cx);
        let dark = matches!(theme.appearance, Appearance::Dark);
        let neutral = theme.system.high_contrast || self.store.window().theme.incognito;
        let ws = self
            .store
            .themes()
            .theme_for(space, self.store.onboarding())
            .filter(|t| !neutral && t.customized && t.point_count > 0);
        let accent = space
            .and_then(|space| self.store.workspaces().find(space))
            .map_or_else(|| self.store.window().theme.accent, |space| space.color);
        let base = theme.palette.gradient_base;
        let weighted = |weight| {
            if neutral || !dark || accent.a() == 0 {
                base
            } else {
                mix(
                    base,
                    crate::chrome::backdrop::core_color_to_rgba(accent),
                    weight,
                )
            }
        };
        resolve_gradient(
            ws,
            dark,
            weighted(theme.palette.gradient_mix_top),
            weighted(theme.palette.gradient_mix_bottom),
            self.window_state().client,
        )
    }

    pub(crate) fn region_for(&self, surface: ChromeSurface) -> Rect {
        match surface {
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal => self.sidebar_layout().sidebar,
            ChromeSurface::Toolbar => self.layout.toolbar,
            ChromeSurface::ToolbarReveal => {
                if self.layout.toolbar_layout == ToolbarLayout::Single
                    && !self.layout.caption_strip.is_empty()
                {
                    self.layout.caption_strip
                } else {
                    self.layout.toolbar
                }
            }
            ChromeSurface::Library => self.library_region(),
            ChromeSurface::Onboarding => self.window_state().client,
            ChromeSurface::StartPage => self.start_page_region(),
            ChromeSurface::Chat(part) => self.chat_region(part),
        }
    }

    /// Applies [`MenuUpdate`] changes, notifies the menu consumer only on
    /// explicit menu effects, and dispatches host callbacks outside the `Store`
    /// borrow (revalidating any new request after any preceding close callback).
    fn apply_menu_update(&mut self, update: MenuUpdate, cx: &mut Context<Self>) {
        self.apply_changes(update.changes, cx);

        if update.closed.is_some() || update.published.is_some() {
            self.sync_menu_reveal_lock(cx);
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }

        if update.closed.is_some() || update.request.is_some() {
            let browser = Rc::clone(&self.browser);
            let weak_self = cx.entity().downgrade();
            let closed = update.closed;
            let request = update.request;
            cx.defer(move |cx| {
                if let Some(closed_id) = closed {
                    browser.menu_closed(closed_id, cx);
                }
                if let Some(req) = request {
                    // Revalidate after any close callback (`docs/embed-design.md:256`).
                    let still_live = weak_self.upgrade().is_some_and(|session| {
                        let s = session.read(cx);
                        s.presented()
                            && s.store()
                                .menu()
                                .is_some_and(|open| open.request.id == req.id)
                    });
                    if still_live {
                        browser.request_menu(req, cx);
                    }
                }
            });
        }
        if update.closed.is_some() {
            self.defer_inline_rename(cx);
        }
    }

    /// Routes the 25-bit [`Dirty`] mask from [`Store`] into narrow entity
    /// notifications in the same turn (`docs/port-ledger.md#scoped-redraw-routing-production-mounts`).
    fn apply_changes(&mut self, mut changes: Changes, cx: &mut Context<Self>) {
        if !self.plugins.active.is_empty() {
            self.follow_plugin_changes(changes, cx);
        }
        let closed = self.store.take_appearance_dismissals();
        if let Some((source, value)) = &closed.boost {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: Store retired serial {} via {source:?} with {changes:?}",
                value.serial
            );
        }
        if closed.theme.is_some() || closed.boost.is_some() || closed.space_draft.is_some() {
            let browser = Rc::clone(&self.browser);
            let session = cx.weak_entity();
            cx.defer(move |cx| {
                if session.upgrade().is_none() {
                    return;
                }
                if let Some((space, value)) = closed.theme {
                    browser.edit_workspace_theme(space, &value, true, cx);
                }
                if let Some((_, value)) = closed.boost {
                    appearance_editors::commit_dismissed_boost(&*browser, &value, cx);
                }
                if let Some(space) = closed.space_draft {
                    let _cancelled = browser.finish_space_draft(space, false, cx);
                }
            });
        }
        if changes.has(Dirty::Images) {
            let images = self.store.take_image_changes();
            let shown = self.image_cache.borrow_mut().follow(&images);
            changes.set(Dirty::Images, shown);
        }
        let detailed_tabs = self.store.take_detailed_tabs();
        if changes.is_empty() {
            return;
        }

        if changes.has(Dirty::Tabs) {
            changes |= self.store.refresh_tab_search();
        }
        if has_any_dirty(changes, &[Dirty::Agent, Dirty::CommandBar]) {
            self.follow_chat(changes, cx);
        }

        if has_any_dirty(changes, &[Dirty::Spaces, Dirty::Containers]) {
            self.reconcile_container_default(cx);
        }

        // Appearance edits mark Theme; an interface-font edit marks only Settings.
        if has_any_dirty(
            changes,
            &[Dirty::Theme, Dirty::Settings, Dirty::Window, Dirty::Spaces],
        ) {
            self.sync_window_theme(cx);
        }

        // Playback notes run only while the window is active
        // (`MediaStack::Render`'s `window_active`). Bounds-only window updates
        // stay off the library signal.
        let window_active = self.store.window().window.flags.has(WindowFlag::Active);
        let activation_changed =
            std::mem::replace(&mut self.window_active, window_active) != window_active;
        let maximized = self.store.window().window.flags.has(WindowFlag::Maximized);
        if std::mem::replace(&mut self.window_maximized, maximized) != maximized
            || activation_changed
        {
            self.repaint_captions(cx);
        }
        if activation_changed {
            self.resume_chat_text(cx);
        }

        if let Some(folder_req) = self.local_folder_menu
            && self.store.folders().find(folder_req.folder_id).is_none()
        {
            self.local_folder_menu = None;
            self.sync_menu_reveal_lock(cx);
            self.menu_signal.update(cx, |_, cx| cx.notify());
        }

        self.discard_removed_rename_target(cx);

        let horizontal_before = self.layout.tabs != TabLayout::Vertical;
        let chat_moved = self.chat_moved();
        let needs_layout = chat_moved
            || has_any_dirty(
                changes,
                &[
                    Dirty::Window,
                    Dirty::Layout,
                    Dirty::Theme,
                    Dirty::Onboarding,
                ],
            )
            || (horizontal_before && has_any_dirty(changes, &[Dirty::Tabs, Dirty::Spaces]))
            || (changes.has(Dirty::CommandBar)
                && self.layout.horizontal_compact()
                && self.layout.toolbar_visible != self.toolbar_revealed())
            || (self
                .store
                .window()
                .prefs()
                .flags
                .has(LayoutFlag::SeamlessToolbar)
                && has_any_dirty(changes, &[Dirty::ActiveTab, Dirty::MultiPage]));

        let needs_backdrop = has_any_dirty(
            changes,
            &[
                Dirty::Theme,
                Dirty::Window,
                Dirty::Layout,
                Dirty::Spaces,
                Dirty::ThemeEditor,
            ],
        );

        let layout_changed = if needs_layout {
            self.recompute_layout(cx)
        } else {
            if needs_backdrop {
                self.sync_theme_ink_and_backdrops(cx);
            }
            false
        };

        let horizontal = self.layout.tabs != TabLayout::Vertical;
        let single_sidebar = self.layout.toolbar_layout == ToolbarLayout::Single;
        if layout_changed || has_any_dirty(changes, &[Dirty::Actions, Dirty::Layout]) {
            self.toolbar_actions.rebuild(&self.store, &self.layout);
        }
        let toolbar_active = self.layout.toolbar_visible
            || self.layout.toolbar_overlays
            || (single_sidebar && !self.layout.caption_strip.is_empty());

        if has_any_dirty(
            changes,
            &[
                Dirty::Tabs,
                Dirty::ActiveTab,
                Dirty::Spaces,
                Dirty::Theme,
                Dirty::Window,
                Dirty::Images,
                Dirty::Text,
                Dirty::MultiPage,
                Dirty::Containers,
                Dirty::WorkspaceEditor,
            ],
        ) || (!layout_changed && changes.has(Dirty::Layout))
            || (single_sidebar && has_any_dirty(changes, &[Dirty::Nav, Dirty::Actions]))
        {
            self.sidebar_signal.update(cx, |_, cx| cx.notify());
        } else if !detailed_tabs.is_empty() {
            self.sidebar_signal.update(cx, |_, cx| {
                for tab in detailed_tabs {
                    cx.emit(TabDetails(tab));
                }
            });
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::Nav,
                Dirty::Actions,
                Dirty::Theme,
                Dirty::Window,
                Dirty::Images,
                Dirty::Text,
                Dirty::PageColor,
                Dirty::ActiveTab,
                Dirty::MultiPage,
                Dirty::Containers,
                Dirty::Spaces,
            ],
        ) || (!layout_changed && toolbar_active && changes.has(Dirty::Layout))
            || (horizontal && has_any_dirty(changes, &[Dirty::Tabs, Dirty::TabDetails]))
        {
            self.toolbar_signal.update(cx, |_, cx| cx.notify());
            if horizontal {
                self.horizontal_strip_signal.update(cx, |_, cx| cx.notify());
            }
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::Onboarding,
                Dirty::Theme,
                Dirty::Window,
                Dirty::Spaces,
                Dirty::Images,
                Dirty::Text,
                Dirty::PrivacyFeatures,
            ],
        ) {
            self.onboarding_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[Dirty::TabPreview, Dirty::Images, Dirty::Theme, Dirty::Text],
        ) {
            self.tab_preview_signal.update(cx, |_, cx| cx.notify());
        }
        // Any change can move or invalidate an open inbox panel.
        if changes.has(Dirty::Inbox) || self.store.inbox().open().is_some() {
            self.inbox_signal.update(cx, |_, cx| cx.notify());
        }
        if has_any_dirty(
            changes,
            &[
                Dirty::MultiPage,
                Dirty::Tabs,
                Dirty::TabDetails,
                Dirty::ActiveTab,
                Dirty::Spaces,
                Dirty::Images,
                Dirty::Theme,
                Dirty::Text,
                Dirty::Window,
                Dirty::Layout,
            ],
        ) {
            self.multi_page_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::TabSwitcher,
                Dirty::Tabs,
                Dirty::TabDetails,
                Dirty::ActiveTab,
                Dirty::Images,
                Dirty::Theme,
                Dirty::Text,
                Dirty::Settings,
            ],
        ) {
            self.tab_switcher_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::CommandBar,
                Dirty::Agent,
                Dirty::Nav,
                Dirty::Actions,
                Dirty::Images,
                Dirty::Theme,
                Dirty::Text,
            ],
        ) {
            self.command_bar_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::Library,
                Dirty::Tabs,
                Dirty::ActiveTab,
                Dirty::Spaces,
                Dirty::Images,
                Dirty::Theme,
                Dirty::Text,
                Dirty::CommandBar,
            ],
        ) || activation_changed
        {
            self.library_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::ThemeEditor,
                Dirty::WorkspaceEditor,
                Dirty::Spaces,
                Dirty::Containers,
                Dirty::Theme,
                Dirty::Text,
                Dirty::Images,
            ],
        )
            // The Space editor covers the whole window, so it follows its size.
            || (self.store.workspace_editor().open
                && has_any_dirty(changes, &[Dirty::Window, Dirty::Layout]))
        {
            self.editors_signal.update(cx, |_, cx| cx.notify());
        }
        self.notify_dialogs(changes, cx);
        self.notify_find_bar(changes, cx);
        self.notify_program_bar(changes, cx);
        self.notify_start_page(changes, cx);
        self.notify_chat(changes, cx);

        if has_any_dirty(
            changes,
            &[
                Dirty::Settings,
                Dirty::Spaces,
                Dirty::Layout,
                Dirty::Theme,
                Dirty::Text,
                Dirty::PrivacyFeatures,
                Dirty::Onboarding,
                Dirty::Containers,
            ],
        ) {
            self.settings_signal.update(cx, |_, cx| cx.notify());
        }

        if has_any_dirty(
            changes,
            &[
                Dirty::BrowserTools,
                Dirty::Images,
                Dirty::Theme,
                Dirty::Text,
            ],
        ) {
            self.browser_tools_signal.update(cx, |_, cx| cx.notify());
        }

        if layout_changed
            || has_any_dirty(
                changes,
                &[
                    Dirty::Loading,
                    Dirty::ActiveTab,
                    Dirty::CommandBar,
                    Dirty::Theme,
                    Dirty::Spaces,
                ],
            )
        {
            self.loading_signal.update(cx, |_, cx| cx.notify());
        }
        if (self.layout.quick || layout_changed)
            && has_any_dirty(
                changes,
                &[
                    Dirty::Library,
                    Dirty::Theme,
                    Dirty::Layout,
                    Dirty::Window,
                    Dirty::Spaces,
                    Dirty::Text,
                ],
            )
        {
            self.quick_window_signal.update(cx, |_, cx| cx.notify());
        }
        self.reconcile_library(cx);
    }

    fn queue_library_refresh(&mut self, cx: &Context<Self>) {
        if std::mem::replace(&mut self.library_refresh_pending, true) {
            return;
        }
        // Host progress samples can arrive in several ABI calls during one
        // native dispatch. Publish the latest Store once on the foreground queue.
        cx.spawn(async |session, cx| {
            let _published = session.update(cx, |session, cx| {
                session.library_refresh_pending = false;
                session.library_signal.update(cx, |_, cx| cx.notify());
                session.reconcile_library(cx);
            });
        })
        .detach();
    }

    fn sync_menu_reveal_lock(&mut self, cx: &mut Context<Self>) {
        let menu_live = self.local_folder_menu.is_some()
            || self.store.menu().is_some_and(|open| open.tree.is_some());
        let (next_sidebar, next_toolbar) = if menu_live {
            (
                self.sidebar_menu_keep_open
                    || (self.layout.sidebar_visible && self.layout.sidebar_overlays),
                self.toolbar_menu_keep_open
                    || (self.layout.toolbar_visible && self.layout.toolbar_overlays),
            )
        } else {
            (false, false)
        };
        if self.sidebar_menu_keep_open != next_sidebar
            || self.toolbar_menu_keep_open != next_toolbar
        {
            self.sidebar_menu_keep_open = next_sidebar;
            self.toolbar_menu_keep_open = next_toolbar;
            self.recompute_layout(cx);
        }
    }

    fn recompute_layout(&mut self, cx: &mut Context<Self>) -> bool {
        let prev = self.layout;
        let tab_count = self.store.visible_tab_count();
        let show_shadows = self.resolved_theme(cx).customization.show_shadows;
        let window_chrome = self.store.window();
        let quick_address_only = window_chrome
            .quick_window()
            .is_some_and(|info| info.address_only);
        let sidebar_creating_space = self.store.workspace_editor().sidebar_creation.is_some();
        let input = ShellLayoutInput {
            look: self.store.settings().look(),
            system_look: self.store.settings().system_look(),
            sidebar_revealed: self.sidebar_revealed(),
            toolbar_revealed: self.toolbar_revealed(),
            native_titlebar: window_chrome.native_titlebar,
            tab_count,
            show_shadows,
            quick_address_only,
            sidebar_visibility: window_chrome.sidebar_visibility,
            sidebar_creating_space,
        };
        let mut next = compute_layout(&window_chrome.window, window_chrome.prefs(), input);
        frame_page(
            &mut next,
            &window_chrome.window,
            window_chrome.prefs(),
            self.page_frame(),
        );
        let changed = prev != next;
        let horizontal_changed =
            (prev.tabs != TabLayout::Vertical) != (next.tabs != TabLayout::Vertical);
        let sidebar_changed = prev.sidebar != next.sidebar
            || prev.sidebar_visible != next.sidebar_visible
            || prev.sidebar_overlays != next.sidebar_overlays
            || prev.sidebar_on_right != next.sidebar_on_right
            || prev.sidebar_icon_only != next.sidebar_icon_only
            || prev.narrow_sidebar_rail != next.narrow_sidebar_rail
            || prev.sidebar_creating_space != next.sidebar_creating_space
            || prev.tabs != next.tabs
            || prev.toolbar_layout != next.toolbar_layout
            || prev.compact_mode != next.compact_mode
            || prev.caption_visible != next.caption_visible
            || prev.caption_overlay != next.caption_overlay
            || prev.single_frameless != next.single_frameless
            || prev.chrome_row_height.to_bits() != next.chrome_row_height.to_bits()
            || (next.toolbar_layout == ToolbarLayout::Single
                && (prev.navigation != next.navigation
                    || prev.caption_strip != next.caption_strip
                    || prev.captions != next.captions));
        let toolbar_changed = prev.toolbar != next.toolbar
            || prev.toolbar_visible != next.toolbar_visible
            || prev.toolbar_overlays != next.toolbar_overlays
            || prev.navigation != next.navigation
            || prev.caption_strip != next.caption_strip
            || prev.captions != next.captions
            || prev.tabs != next.tabs
            || prev.toolbar_layout != next.toolbar_layout
            || prev.seamless_toolbar != next.seamless_toolbar
            || prev.compact_mode != next.compact_mode
            || prev.caption_visible != next.caption_visible
            || prev.caption_overlay != next.caption_overlay
            || prev.single_frameless != next.single_frameless
            || prev.chrome_row_height.to_bits() != next.chrome_row_height.to_bits();
        let strip_changed = horizontal_changed
            || (next.tabs != TabLayout::Vertical && prev.tab_strip != next.tab_strip);
        self.layout = next;

        let prev_sidebar_reveal = prev.sidebar_visible && prev.sidebar_overlays;
        let next_sidebar_reveal = next.sidebar_visible && next.sidebar_overlays;
        let prev_toolbar_reveal = prev.toolbar_visible && prev.toolbar_overlays;
        let next_toolbar_reveal = next.toolbar_visible && next.toolbar_overlays;
        let animate_reveal = self.resolved_theme(cx).animations_enabled(cx)
            && self.resolved_theme(cx).customization.motion_speed.scale() > 0.0;
        self.follow_sidebar(&prev, &next, animate_reveal, cx);

        if !next_sidebar_reveal {
            self.sidebar_reveal_state = RevealMeasureState::Inactive;
        } else if !prev_sidebar_reveal || self.sidebar_reveal_state == RevealMeasureState::Inactive
        {
            self.sidebar_reveal_state = if animate_reveal {
                RevealMeasureState::Sliding
            } else {
                RevealMeasureState::AwaitingSettledPrepaint
            };
        }

        if !next_toolbar_reveal {
            self.toolbar_reveal_state = RevealMeasureState::Inactive;
        } else if !prev_toolbar_reveal || self.toolbar_reveal_state == RevealMeasureState::Inactive
        {
            self.toolbar_reveal_state = if animate_reveal {
                RevealMeasureState::Sliding
            } else {
                RevealMeasureState::AwaitingSettledPrepaint
            };
        }
        // A bar that holds only the window buttons isn't measured, so nothing
        // else reports them.
        if prev.captions != next.captions {
            self.schedule_deferred_caption_publish(cx);
        }

        self.sync_theme_ink_and_backdrops(cx);
        self.place_chat(cx);

        if prev.sidebar_visible && !next.sidebar_visible {
            self.stop_workspace_swipe(cx);
        }

        if changed {
            if sidebar_changed {
                self.sidebar_signal.update(cx, |_, cx| cx.notify());
                self.splitter_signal.update(cx, |_, cx| cx.notify());
            }
            let next_caption_bar = next.toolbar_layout == ToolbarLayout::Single
                && !next.caption_strip.is_empty()
                && !next.quick;
            if toolbar_changed
                && (prev.toolbar_visible
                    || prev.toolbar_overlays
                    || next.toolbar_visible
                    || next.toolbar_overlays
                    || next_caption_bar)
            {
                self.toolbar_signal.update(cx, |_, cx| cx.notify());
            }
            if strip_changed {
                self.horizontal_strip_signal.update(cx, |_, cx| cx.notify());
            }
            let surface_hid = (prev.sidebar_visible && !next.sidebar_visible)
                || (prev.toolbar_visible && !next.toolbar_visible);
            let reveal_started = (!prev_sidebar_reveal && next_sidebar_reveal)
                || (!prev_toolbar_reveal && next_toolbar_reveal);
            if surface_hid || reveal_started {
                self.schedule_deferred_caption_publish(cx);
            }
            cx.notify();
        }
        changed
    }

    fn sync_theme_ink_and_backdrops(&mut self, cx: &mut Context<Self>) {
        let docked_clear = self.resolved_theme(cx).native_window_material;
        if std::mem::replace(&mut self.docked_chrome_clear, docked_clear) != docked_clear {
            cx.refresh_window_context(self.theme_owner);
        }
        self.reveal_chrome_clear = docked_clear && reveal_material::available(cx);
        let reveal_clear = self.reveal_chrome_clear;

        let gradient = self.active_gradient(cx);
        let window_state = self.window_state();
        let client = window_state.client;
        let scale = window_state.scale_factor.max(1.0);
        let high_contrast = self.resolved_theme(cx).system.high_contrast;

        let sync = |entity: &Entity<GradientSurface>, visible: bool, region: Rect, cx: &mut App| {
            let target = if visible { region } else { Rect::default() };
            sync_backdrop_surface(entity, gradient, client, target, scale, high_contrast, cx);
        };

        let layout = self.layout;
        let sidebar = self.sidebar_layout();
        let space = self.store.workspaces().active();
        let changed_space = self.last_gradient_space.is_some() && self.last_gradient_space != space;
        self.last_gradient_space = space;
        let regions = [
            (
                &self.sidebar_backdrop,
                sidebar.sidebar_visible && !sidebar.sidebar_overlays && !docked_clear,
            ),
            (
                &self.toolbar_backdrop,
                layout.toolbar_visible && !layout.toolbar_overlays && !docked_clear,
            ),
            (
                &self.sidebar_reveal_backdrop,
                sidebar.sidebar_visible && sidebar.sidebar_overlays && !reveal_clear,
            ),
            (
                &self.toolbar_reveal_backdrop,
                !reveal_clear
                    && (layout.toolbar_visible && layout.toolbar_overlays
                        || layout.toolbar_layout == ToolbarLayout::Single
                            && !layout.caption_strip.is_empty()
                            && !layout.quick),
            ),
        ];
        let theme = self.resolved_theme(cx);
        let new_ink = theme.chrome_ink;
        let prior_ink = self.workspace_ink.replace(new_ink);
        // A committed swipe hands its fraction and rasters to this blend; any
        // other preview is stale once the space changes.
        let handoff = if changed_space {
            self.workspace_swipe_backdrop.take_handoff(space, cx)
        } else {
            None
        };
        let theme = self.resolved_theme(cx);
        if !theme.animations_enabled(cx) || !self.presented() {
            self.workspace_ink_blend = None;
            for (entity, _) in regions {
                entity.update(cx, |surface, cx| surface.cancel_blend(cx));
            }
        } else if changed_space {
            let members = regions.map(|(entity, visible)| {
                (visible && entity.read(cx).can_blend(gradient, client, scale)).then_some(entity)
            });
            let batch = BlendBatch::new(
                members,
                [
                    self.sidebar_signal.entity_id(),
                    self.toolbar_signal.entity_id(),
                ],
                theme.duration(kr_ui::tokens::motion::WORKSPACE_BLEND_MS),
            );
            let previous = self
                .workspace_ink_blend
                .as_ref()
                .map(|blend| blend.sample(Instant::now()).0)
                .or(prior_ink);
            self.workspace_ink_blend =
                previous
                    .filter(|ink| *ink != new_ink)
                    .map(|from| ChromeInkBlend {
                        from,
                        to: new_ink,
                        clock: batch.clone(),
                    });
            let seeds = handoff.map_or([None, None, None, None], |handoff| {
                let fraction = handoff.fraction;
                handoff
                    .frames
                    .map(|frame| frame.map(|frame| (fraction, frame)))
            });
            for (entity, seed) in members.into_iter().zip(seeds) {
                if let Some(entity) = entity {
                    entity.update(cx, |surface, cx| {
                        surface.begin_blend(batch.clone(), gradient, seed, cx);
                    });
                }
            }
        } else if prior_ink != Some(new_ink) {
            self.workspace_ink_blend = None;
        }
        sync(
            &self.sidebar_backdrop,
            sidebar.sidebar_visible && !sidebar.sidebar_overlays && !docked_clear,
            sidebar.sidebar,
            cx,
        );
        sync(
            &self.toolbar_backdrop,
            layout.toolbar_visible && !layout.toolbar_overlays && !docked_clear,
            layout.toolbar,
            cx,
        );
        self.sync_start_page_backdrop(cx);
        let sidebar_reveal_active = sidebar.sidebar_visible && sidebar.sidebar_overlays;
        let sidebar_compact = matches!(
            layout.compact_mode,
            CompactMode::HideSidebar | CompactMode::HideBoth
        );
        if sidebar_reveal_active {
            sync(&self.sidebar_reveal_backdrop, true, sidebar.sidebar, cx);
        } else if sidebar_compact && !high_contrast && !client.is_empty() {
            retain_backdrop_surface(
                &self.sidebar_reveal_backdrop,
                gradient,
                scale,
                high_contrast,
                cx,
            );
        } else {
            sync(&self.sidebar_reveal_backdrop, false, Rect::default(), cx);
        }
        let caption_bar_active = layout.toolbar_layout == ToolbarLayout::Single
            && !layout.caption_strip.is_empty()
            && !layout.quick;
        let toolbar_reveal_active =
            (layout.toolbar_visible && layout.toolbar_overlays) || caption_bar_active;
        let toolbar_reveal_region = if caption_bar_active {
            layout.caption_strip
        } else {
            layout.toolbar
        };
        let toolbar_compact = matches!(
            layout.compact_mode,
            CompactMode::HideToolbar | CompactMode::HideBoth
        ) || (layout.toolbar_layout == ToolbarLayout::Single
            && layout.caption_overlay);
        if toolbar_reveal_active {
            sync(
                &self.toolbar_reveal_backdrop,
                true,
                toolbar_reveal_region,
                cx,
            );
        } else if toolbar_compact && !high_contrast && !client.is_empty() {
            retain_backdrop_surface(
                &self.toolbar_reveal_backdrop,
                gradient,
                scale,
                high_contrast,
                cx,
            );
        } else {
            sync(&self.toolbar_reveal_backdrop, false, Rect::default(), cx);
        }
        // A closing panel keeps its last frame while it slides out.
        if self.library_shown() {
            sync(&self.library_backdrop, true, self.library_region(), cx);
        }
        sync(
            &self.onboarding_backdrop,
            self.store.onboarding().open,
            client,
            cx,
        );
        self.sync_swipe_backdrop(cx);
    }
}

fn has_any_dirty(changes: Changes, bits: &[Dirty]) -> bool {
    bits.iter().any(|&bit| changes.has(bit))
}

impl ShellSession {
    /// Opens Settings to `requested` (or the retained section when `None`),
    /// syncing host capabilities and deferring visibility notifications.
    pub fn open_settings(
        &mut self,
        requested: Option<kr_core::model::settings::SettingsSection>,
        cx: &mut Context<Self>,
    ) -> kr_core::core::result::Result {
        let caps = kr_core::state::store::SettingsHostCapabilities {
            appearance_editable: self.browser.can_edit_appearance(),
            look_editable: self.browser.can_edit_look(),
            layout_editable: self.browser.can_edit_layout(),
            browser_editable: self.browser.can_edit_settings(),
            actionable: self.browser.can_invoke_settings(),
            default_actionable: self.browser.can_set_default_browser(),
            shortcuts_available: self.browser.can_edit_shortcuts(),
            sleep_available: self.browser.can_sleep_tabs(),
            capabilities: kr_core::state::settings_state::SettingsCapabilities {
                workspace_switchable: self.browser.can_switch_space(),
                workspace_editable: self.browser.can_edit_workspaces(),
                default_editable: self.browser.can_set_default_browser(),
                permissions_available: self.browser.can_open_site_settings(),
                sync_available: self.browser.can_sync(),
            },
        };
        let cap_changes = self.store.sync_settings_capabilities(caps);
        let (open_changes, previous, active) = self.store.open_settings(
            requested,
            caps.appearance_editable,
            caps.layout_editable,
            caps.shortcuts_available,
        )?;
        let privacy_visible = active.lists_optional_features();
        let privacy_changes = self.store.set_privacy_visible(
            privacy_visible,
            self.browser.can_edit_privacy_features(),
            self.browser.can_relaunch_browser(),
        );
        self.apply_changes(cap_changes | open_changes | privacy_changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Some(prev) = previous
                && prev != active
            {
                if prev.lists_optional_features() {
                    browser.privacy_features_visibility_changed(false, cx);
                } else if prev == kr_core::model::settings::SettingsSection::KeyboardShortcuts {
                    browser.suspend_shortcuts(false, cx);
                }
                browser.settings_visibility_changed(prev, false, cx);
            }
            if active.lists_optional_features() {
                browser.privacy_features_visibility_changed(true, cx);
            } else if active == kr_core::model::settings::SettingsSection::KeyboardShortcuts {
                browser.request_shortcuts(cx);
            }
            browser.settings_visibility_changed(active, true, cx);
        });
        self.watch_sync(cx);
        Ok(())
    }

    /// Closes Settings and notifies the host when visibility changes.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        let (changes, previous) = self.store.close_settings();
        let editable = self.browser.can_edit_privacy_features();
        let relaunch = self.browser.can_relaunch_browser();
        let privacy_changes = self.store.set_privacy_visible(false, editable, relaunch);
        self.apply_changes(changes | privacy_changes, cx);
        if let Some(section) = previous {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| {
                if section.lists_optional_features() {
                    browser.privacy_features_visibility_changed(false, cx);
                } else if section == kr_core::model::settings::SettingsSection::KeyboardShortcuts {
                    browser.suspend_shortcuts(false, cx);
                }
                browser.settings_visibility_changed(section, false, cx);
            });
        }
        self.watch_sync(cx);
    }

    /// Switches Settings to `section` and notifies the host on change.
    pub fn select_settings_section(
        &mut self,
        section: kr_core::model::settings::SettingsSection,
        cx: &mut Context<Self>,
    ) {
        let shortcuts_available = self.browser.can_edit_shortcuts();
        let (changes, previous) = self
            .store
            .select_settings_section(section, shortcuts_available);
        let privacy_visible = section.lists_optional_features();
        let privacy_changes = self.store.set_privacy_visible(
            privacy_visible,
            self.browser.can_edit_privacy_features(),
            self.browser.can_relaunch_browser(),
        );
        self.apply_changes(changes | privacy_changes, cx);
        if let Some(prev) = previous {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| {
                if prev.lists_optional_features() {
                    browser.privacy_features_visibility_changed(false, cx);
                } else if prev == kr_core::model::settings::SettingsSection::KeyboardShortcuts {
                    browser.suspend_shortcuts(false, cx);
                }
                browser.settings_visibility_changed(prev, false, cx);
                if section.lists_optional_features() {
                    browser.privacy_features_visibility_changed(true, cx);
                } else if section == kr_core::model::settings::SettingsSection::KeyboardShortcuts {
                    browser.request_shortcuts(cx);
                }
                browser.settings_visibility_changed(section, true, cx);
            });
        }
        self.watch_sync(cx);
    }

    /// Persists the Settings navigation pane collapsed preference.
    pub fn set_settings_navigation_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        let changes = self.store.set_settings_navigation_collapsed(collapsed);
        self.apply_changes(changes, cx);
    }

    /// Validates and forwards an appearance edit from Settings.
    pub fn edit_settings_appearance(
        &self,
        edit: kr_core::model::appearance::AppearanceEdit,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = self.store.plan_appearance_edit(edit) else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_appearance_prefs(next, None, cx));
    }

    /// Validates and forwards a layout card selection from Settings.
    pub fn select_settings_layout(
        &mut self,
        choice: kr_core::model::settings::LayoutChoice,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = self.store.plan_settings_layout_choice(choice) else {
            return;
        };
        self.dispatch(
            kr_core::command::UiCommand::Layout(
                kr_core::command::layout::LayoutAction::CommitSettings(next),
            ),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }

    /// Validates and forwards a layout toggle/choice edit from Settings.
    pub fn edit_settings_layout(
        &mut self,
        edit: kr_core::model::settings::LayoutEdit,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = self.store.plan_settings_layout_edit(edit) else {
            return;
        };
        self.dispatch(
            kr_core::command::UiCommand::Layout(
                kr_core::command::layout::LayoutAction::CommitSettings(next),
            ),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }

    /// Begins a pending browser-owned setting edit and forwards it to the host.
    pub fn edit_browser_setting(
        &mut self,
        setting: kr_core::model::browser_settings::BrowserSetting,
        value: u32,
        cx: &mut Context<Self>,
    ) {
        let Some((request, changes)) = self.store.begin_browser_setting_edit(setting, value) else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.edit_browser_setting(request, setting, value, cx));
    }

    /// Begins a pending default search-engine change and forwards it to the host.
    pub fn set_default_search_engine(
        &mut self,
        engine: kr_core::core::ids::SearchEngineId,
        cx: &mut Context<Self>,
    ) {
        let Some(changes) = self.store.begin_search_engine_change(engine) else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_default_search_engine(engine, cx));
    }

    /// Begins a pending Settings host action and forwards it to the host.
    pub fn invoke_settings_action(
        &mut self,
        action: kr_core::model::browser_settings::SettingsAction,
        cx: &mut Context<Self>,
    ) {
        let Some((request, changes)) = self.store.begin_settings_action(action) else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if action == kr_core::model::browser_settings::SettingsAction::MakeDefault {
                browser.request_default_browser(request, cx);
            } else {
                browser.invoke_settings_action(request, action, cx);
            }
        });
    }

    /// Requests enabling or disabling an optional privacy feature
    /// (`Shell::OnPrivacyFeatureChanged`, `privacy_features_controller.cpp:47-55`).
    pub fn request_privacy_feature(
        &mut self,
        id: kr_core::core::ids::PrivacyFeatureId,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let (send, changes) = self.store.request_privacy_feature(id, enabled);
        self.apply_changes(changes, cx);
        if send {
            let browser = Rc::clone(&self.browser);
            let weak = cx.entity().downgrade();
            cx.defer(move |cx| {
                let accepted = browser.set_privacy_feature(id, enabled, cx).is_ok();
                drop(weak.update(cx, |session, cx| {
                    session.settle_privacy_feature(id, enabled, accepted, cx);
                }));
            });
        }
    }

    /// Completes or cancels the optional privacy feature consent prompt
    /// (`Shell::OnPrivacyFeatureConfirmed`, `privacy_features_controller.cpp:56-68`).
    pub fn confirm_privacy_feature(
        &mut self,
        id: kr_core::core::ids::PrivacyFeatureId,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        if self.store.privacy_features().confirmation != Some(id) {
            return;
        }
        if !accepted {
            let changes = self.store.cancel_privacy_confirmation();
            self.apply_changes(changes, cx);
            return;
        }
        let (send, changes) = self.store.confirm_privacy_feature(id);
        let enabled = self.store.privacy_features().pending(id);
        self.apply_changes(changes, cx);
        if let Some(enabled) = enabled.filter(|_| send) {
            let browser = Rc::clone(&self.browser);
            let weak = cx.entity().downgrade();
            cx.defer(move |cx| {
                let accepted = browser.set_privacy_feature(id, enabled, cx).is_ok();
                drop(weak.update(cx, |session, cx| {
                    session.settle_privacy_feature(id, enabled, accepted, cx);
                }));
            });
        }
    }

    fn settle_privacy_feature(
        &mut self,
        id: kr_core::core::ids::PrivacyFeatureId,
        enabled: bool,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        if !accepted {
            let changes = self.store.reject_privacy_feature(id);
            self.apply_changes(changes, cx);
        } else if enabled {
            self.land_onboarding_privacy(cx);
        }
    }

    /// Opens an optional privacy feature's manage URL in a new tab and dismisses
    /// Settings (`Shell::OnPrivacyFeatureManage`, `privacy_features_controller.cpp:69-77`).
    pub fn manage_privacy_feature(
        &mut self,
        id: kr_core::core::ids::PrivacyFeatureId,
        cx: &mut Context<Self>,
    ) {
        let state = self.store.privacy_features();
        let url = state
            .visible
            .then(|| state.find(id))
            .flatten()
            .filter(|item| !item.manage_url.is_empty())
            .map(|item| item.manage_url.clone());
        let Some(url) = url else {
            return;
        };
        let dismiss = self.store.settings().open;
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.navigate(&url, kr_core::model::navigation::Disposition::NewTab, cx);
        });
        if dismiss {
            self.close_settings(cx);
        }
    }

    /// Relaunches the browser when an optional privacy feature awaits restart
    /// (`Shell::OnPrivacyRelaunch`, `privacy_features_controller.cpp:78-87`).
    pub fn relaunch_for_privacy(&self, cx: &mut Context<Self>) {
        let state = self.store.privacy_features();
        if !state.visible
            || !state.can_relaunch
            || !state.features().iter().any(|item| {
                item.flags
                    .has(kr_core::model::privacy_features::PrivacyFeatureFlag::RestartPending)
            })
        {
            return;
        }
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.relaunch_browser(cx));
    }

    /// Sends a keyboard shortcut edit request and handles conflict/rejection.
    pub fn suspend_shortcuts(&self, suspended: bool, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.suspend_shortcuts(suspended, cx));
    }

    /// Sends a local model command (`Download`, `Remove`, `Select`).
    pub fn manage_local_model(
        &self,
        kind: kr_core::model::local_models::LocalModelKind,
        id: u32,
        command: kr_core::model::local_models::LocalModelCommand,
        cx: &mut Context<Self>,
    ) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Err(err) = browser.manage_local_model(kind, id, command, cx) {
                log::warn!("settings: local model command rejected: {err:?}");
            }
        });
    }
}

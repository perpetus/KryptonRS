//! Host-readable shell snapshot mirrored outside GPUI `App`.
//!
//! Synchronous ABI queries, validation gates, and host geometry publications
//! read this snapshot rather than entering `App`, and accepted ABI mutations
//! update relevant fields immediately so sequential calls inside one host
//! callback observe prior accepted calls even before queued tasks drain.

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU32,
    sync::atomic::{AtomicBool, Ordering},
};

use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::{ActionId, SpaceId, TabId},
    },
    layout::{
        drag_regions::DragRegions,
        frame_hit_test::{FrameGeometry, FrameHit, hit_test_frame},
        page_frame::{PageFrame, frame_page},
        shell_layout::{ShellLayout, ShellLayoutInput, can_override_sidebar, compute_layout},
        window_buttons::WindowButtonTargets,
    },
    metrics::{tabs, toolbar, window},
    model::{
        actions::Action,
        layout::{LayoutFlag, LayoutPrefs, TabLayout, browser_layout_of, tab_layout_of},
        look::ResolvedLook,
        menu::MenuKind,
        onboarding::OnboardingStep,
        space::Space,
        window::{AnchorTarget, Element, NativeTitleBarMetrics, WindowState},
    },
    state::store::{Changes, Dirty, Store},
};
use kr_shell::{ChatPart, ChromeSurface, ShellSession};

#[derive(Clone, Copy, Debug)]
pub(super) struct ShellMetricsSnapshot {
    pub(super) minimum_width: f32,
    pub(super) minimum_height: f32,
}

impl ShellMetricsSnapshot {
    #[must_use]
    pub(super) fn from_layout(layout: &ShellLayout) -> Self {
        Self {
            minimum_width: window::MINIMUM_PAGE_WIDTH
                .max(layout.native_titlebar.left_inset + layout.native_titlebar.right_inset)
                + window::WINDOW_MARGIN * 2.0,
            minimum_height: toolbar::HEIGHT.max(layout.native_titlebar.height)
                + tabs::HEIGHT
                + window::WINDOW_MARGIN * 2.0,
        }
    }

    #[must_use]
    pub(super) const fn matches(self, other: Self) -> bool {
        self.minimum_width.to_bits() == other.minimum_width.to_bits()
            && self.minimum_height.to_bits() == other.minimum_height.to_bits()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ContentBoundsSnapshot {
    pub(super) rect: Rect,
    pub(super) top_radius: f32,
    pub(super) bottom_radius: f32,
}

impl ContentBoundsSnapshot {
    #[must_use]
    pub(super) const fn from_layout(layout: &ShellLayout) -> Self {
        Self {
            // The chat can stand in the page's place.
            rect: if layout.chat_page {
                Rect {
                    x: layout.card.x,
                    y: layout.card.y,
                    width: 0.0,
                    height: 0.0,
                }
            } else {
                layout.card
            },
            top_radius: if layout.seamless_toolbar {
                0.0
            } else {
                layout.card_radius
            },
            bottom_radius: layout.card_radius,
        }
    }

    #[must_use]
    pub(super) fn matches(self, other: Self) -> bool {
        self.rect == other.rect
            && self.top_radius.to_bits() == other.top_radius.to_bits()
            && self.bottom_radius.to_bits() == other.bottom_radius.to_bits()
    }
}

#[derive(Default)]
pub(super) struct GeometryCache {
    pub(super) last_metrics: Option<ShellMetricsSnapshot>,
    pub(super) last_content_bounds: Option<ContentBoundsSnapshot>,
    #[cfg(target_os = "linux")]
    pub(super) last_drag_regions: Vec<Rect>,
}

/// First-run setup over the whole client. It owns input over the chrome under
/// it, except in a strip that moves the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OnboardingCover {
    /// The step to report if the window closes before setup has reported.
    pub(super) unreported: Option<OnboardingStep>,
    /// The part of the move strip that setup's card covers, if any.
    card: Rect,
}

fn onboarding_cover(store: &Store, card: Rect) -> Option<OnboardingCover> {
    let onboarding = store.onboarding();
    onboarding.open.then(|| OnboardingCover {
        unreported: (!onboarding.reported).then_some(onboarding.step),
        card,
    })
}

/// Whether a surface that takes all chrome input is open.
fn has_modal(store: &Store) -> bool {
    store.settings().open || store.multi_page().chooser().is_some() || store.onboarding().open
}

#[derive(Default)]
pub(super) struct ShellSnapshot {
    pub(super) layout: ShellLayout,
    /// The window with the sidebar that is sliding out.
    pub(super) sidebar_leaving: Option<ChromeSurface>,
    pub(super) window: WindowState,
    pub(super) presented: bool,
    pub(super) command_bar_open: bool,
    pub(super) library_open: bool,
    /// Open, or being swiped in.
    pub(super) library_shown: bool,
    /// The panel's window, and the part of it the panel covers.
    pub(super) library: Rect,
    pub(super) library_panel: Rect,
    /// Where the new tab page covers the browser's page, if it's shown.
    pub(super) start_page: Rect,
    /// The interface's two parts of the chat, if the window shows it.
    pub(super) chat_top: Rect,
    pub(super) chat_bottom: Rect,
    /// The strip that changes the chat's width.
    pub(super) chat_edge: Rect,
    pub(super) editor_open: bool,
    pub(super) boost_serial: Option<u32>,
    pub(super) inline_rename: Option<gpui::EntityId>,
    pub(super) modal_open: bool,
    pub(super) onboarding: Option<OnboardingCover>,
    pub(super) menu_id: Option<NonZeroU32>,
    pub(super) folder_menu_serial: Option<u32>,
    pub(super) menu_kind: Option<MenuKind>,
    /// The extension whose popup is open.
    pub(super) extension_popup: Option<ActionId>,
    pub(super) theme_dark: bool,
    pub(super) theme_high_contrast: bool,
    pub(super) switcher_open: bool,
    pub(super) url_drag_active: bool,
    pub(super) url_drag_point: Point,
    prefs: LayoutPrefs,
    native_titlebar: NativeTitleBarMetrics,
    page: PageFrame,
    sidebar_visibility: Option<bool>,
    sidebar_creating_space: bool,
    pub(super) look: ResolvedLook,
    pub(super) system_look: ResolvedLook,
    sidebar_revealed: bool,
    toolbar_revealed: bool,
    show_shadows: bool,
    quick_address_only: bool,
    tab_count: usize,
    active_space: Option<SpaceId>,
    pub(super) active_tab: Option<TabId>,
    spaces: HashSet<SpaceId>,
    actions: Vec<ActionId>,
    tabs: HashMap<TabId, Option<SpaceId>>,
    drag_builder: DragRegions,
    drag_candidates: Vec<Rect>,
    /// Measured interactive controls inside the move areas, in client DIPs.
    /// `None` until the chrome publishes them: the move areas then fail closed.
    caption_controls: Option<Vec<Rect>>,
    /// Where the system takes the pointer for the joined toolbar's buttons.
    window_buttons: WindowButtonTargets,
    /// The title bar has yet to read the controls or buttons above.
    caption_input_stale: bool,
    effective_drag_regions: Vec<Rect>,
}

impl ShellSnapshot {
    pub(super) fn glance_controls_on_left(&self) -> bool {
        use kr_core::model::layout::{LayoutFlag, TabLayout, tab_layout_of};

        tab_layout_of(self.prefs.flags) == TabLayout::Vertical
            && self.prefs.flags.has(LayoutFlag::SidebarRight)
    }

    pub(super) fn sync_from_store(&mut self, store: &Store, changes: Changes) {
        if changes.has(Dirty::Window) {
            self.window = store.window().window;
            self.native_titlebar = store.window().native_titlebar;
            self.sidebar_visibility = store.window().sidebar_visibility;
            self.quick_address_only = store
                .window()
                .quick_window()
                .is_some_and(|info| info.address_only);
        }
        if changes.has(Dirty::Layout) {
            self.prefs = *store.window().prefs();
            self.sidebar_visibility = store.window().sidebar_visibility;
            self.native_titlebar = store.window().native_titlebar;
            self.look = store.settings().look();
            self.system_look = store.settings().system_look();
        }
        if changes.has(Dirty::WorkspaceEditor) {
            self.sidebar_creating_space = store.workspace_editor().sidebar_creation.is_some();
        }
        if changes.has(Dirty::CommandBar) {
            self.command_bar_open = store.command_bar().open;
        }
        self.library_open = self.presented && store.library().open;
        self.editor_open = store.tab_switcher().open
            || store.workspace_editor().sidebar_creation.is_some()
            || store.workspace_editor().open
            || store.themes().editor().is_some();
        let boost = store.boost_editor();
        self.boost_serial = (boost.open && !boost.picking).then_some(boost.draft.serial);
        self.modal_open = has_modal(store);
        let card = self
            .onboarding
            .map_or_else(Rect::default, |cover| cover.card);
        self.onboarding = onboarding_cover(store, card);
        self.theme_dark = store.window().theme.dark;
        self.theme_high_contrast = store.window().theme.high_contrast;
        self.switcher_open = store.tab_switcher().open;
        self.menu_id = store.menu().map(|open| open.request.id);
        self.menu_kind = store.menu().map(|open| open.request.kind);
        if changes.has(Dirty::Actions) {
            self.record_actions(store.actions());
            self.extension_popup = store.extension_popup();
        }
        if changes.has(Dirty::Spaces) {
            self.record_spaces(store.workspaces().spaces(), store.workspaces().active());
        }
        self.active_tab = store.tabs().active();
        self.tab_count = store.visible_tab_count();
    }

    pub(super) fn sync_session(&mut self, session: &ShellSession) {
        self.inline_rename = session.inline_rename_id();
        let store = session.store();
        let window_chrome = store.window();
        self.layout = session.layout();
        self.sidebar_leaving = session.sidebar_leaving();
        self.window = session.window_state();
        self.prefs = *window_chrome.prefs();
        self.native_titlebar = window_chrome.native_titlebar;
        self.sidebar_visibility = window_chrome.sidebar_visibility;
        self.quick_address_only = window_chrome
            .quick_window()
            .is_some_and(|info| info.address_only);
        self.sidebar_creating_space = store.workspace_editor().sidebar_creation.is_some();
        self.look = store.settings().look();
        self.system_look = store.settings().system_look();
        self.sidebar_revealed = session.sidebar_revealed();
        self.toolbar_revealed = session.toolbar_revealed();
        self.show_shadows = true;
        self.page = session.page_frame();
        self.active_tab = store.tabs().active();
        self.tab_count = store.visible_tab_count();
        self.presented = session.presented();
        self.command_bar_open = store.command_bar().open;
        self.library_open = session.library_open();
        self.library_shown = session.library_shown();
        self.library = session.library_region();
        self.library_panel = session.library_bounds();
        self.start_page = session.start_page_region();
        self.chat_top = session.chat_region(ChatPart::Top);
        self.chat_bottom = session.chat_region(ChatPart::Bottom);
        self.chat_edge = session.chat_region(ChatPart::Edge);
        self.switcher_open = store.tab_switcher().open;
        self.editor_open = self.switcher_open
            || store.workspace_editor().sidebar_creation.is_some()
            || store.workspace_editor().open
            || store.themes().editor().is_some();
        let boost = store.boost_editor();
        self.boost_serial = (boost.open && !boost.picking).then_some(boost.draft.serial);
        self.modal_open = has_modal(store);
        self.onboarding = onboarding_cover(store, session.onboarding_card());
        self.menu_id = session.menu().map(|open| open.request.id);
        self.folder_menu_serial = session.folder_menu_serial();
        self.menu_kind = session.menu().map(|open| open.request.kind);
        self.extension_popup = store.extension_popup();
        self.refresh_drag_regions();
    }

    pub(super) fn sync_tabs_from_store(&mut self, store: &Store) {
        self.tabs.clear();
        for tab in store.tabs().tabs() {
            self.tabs.insert(tab.id, tab.space);
        }
        self.tab_count = store.visible_tab_count();
    }

    pub(super) fn record_tab_insert(&mut self, id: TabId, space: Option<SpaceId>) {
        self.tabs.insert(id, space);
    }

    pub(super) fn record_tab_update(&mut self, id: TabId, space: Option<SpaceId>) {
        if let Some(entry) = self.tabs.get_mut(&id) {
            *entry = space;
        }
    }

    pub(super) fn record_tab_remove(&mut self, id: TabId) {
        self.tabs.remove(&id);
        if self.active_tab == Some(id) {
            self.active_tab = None;
        }
    }

    pub(super) fn record_spaces(&mut self, spaces: &[Space], active: Option<SpaceId>) {
        self.active_space = active;
        self.spaces.clear();
        self.spaces
            .extend(spaces.iter().filter_map(|space| space.id));
    }

    pub(super) fn record_actions(&mut self, actions: &[Action]) {
        self.actions.clear();
        self.actions.extend(actions.iter().map(|row| row.id));
    }

    pub(super) fn record_window_state(&mut self, state: WindowState) {
        self.window = state;
        self.recompute_layout_snapshot();
    }

    pub(super) fn record_layout_prefs(&mut self, prefs: LayoutPrefs) {
        let previous = self.prefs.flags;
        let same_mode = tab_layout_of(previous) == tab_layout_of(prefs.flags)
            && browser_layout_of(previous) == browser_layout_of(prefs.flags)
            && previous.has(LayoutFlag::CompactMode) == prefs.flags.has(LayoutFlag::CompactMode);
        if !same_mode {
            self.sidebar_visibility = None;
        }
        if previous != prefs.flags {
            self.sidebar_revealed = false;
            self.toolbar_revealed = false;
        }
        self.prefs = prefs;
        self.recompute_layout_snapshot();
    }

    pub(super) fn record_modal(&mut self, store: &Store) {
        self.modal_open = has_modal(store);
    }

    pub(super) fn record_command_bar_open(&mut self, open: bool) {
        self.command_bar_open = open;
    }

    /// Whether the toolbar shows the window buttons, in place of the system's.
    #[must_use]
    pub(super) fn joined_captions(&self) -> bool {
        (self.layout.joined_captions || self.layout.captions.shown())
            && self.presented
            && !self.fullscreen()
            && self.onboarding.is_none()
    }

    /// Classifies a frame point in client DIPs (`native_frame.cpp:220-231`).
    ///
    /// A joined toolbar's buttons reach the window's top edge, so only the
    /// `border` the system draws resizes there.
    #[must_use]
    pub(super) fn hit_test_frame(
        &self,
        point: Point,
        frame: &FrameGeometry,
        border: f32,
    ) -> FrameHit {
        let mut geometry = FrameGeometry {
            fullscreen: self.fullscreen(),
            ..*frame
        };
        if self.joined_captions() && point.y < frame.client.y + frame.client.height / 2.0 {
            geometry.resize_y = geometry.resize_y.min(border);
        }
        hit_test_frame(&geometry, point, &self.effective_drag_regions)
    }

    /// The parts of the bars that move the window. There are none while something
    /// over them takes the pointer, or in fullscreen.
    #[cfg(target_os = "linux")]
    #[must_use]
    pub(super) fn window_drag_regions(&self) -> &[Rect] {
        if self.caption_blocked() || self.fullscreen() {
            &[]
        } else {
            &self.effective_drag_regions
        }
    }

    /// Whether a press at `point` moves the window.
    #[cfg(target_os = "linux")]
    #[must_use]
    pub(super) fn moves_window(&self, point: Point) -> bool {
        self.window_drag_regions()
            .iter()
            .any(|region| region.contains(point))
    }

    #[cfg(target_os = "linux")]
    #[must_use]
    pub(super) fn window_active(&self) -> bool {
        self.window
            .flags
            .has(kr_core::model::window::WindowFlag::Active)
    }

    /// Whether `point` is in the Library's window but beside its panel. That
    /// part shows the page, which takes the pointer there.
    #[must_use]
    pub(super) const fn beside_library(&self, point: Point) -> bool {
        !self.library_panel.contains(point)
    }

    #[must_use]
    pub(super) fn fullscreen(&self) -> bool {
        use kr_core::model::window::WindowFlag;
        self.window.flags.has(WindowFlag::Fullscreen)
            || self.window.flags.has(WindowFlag::TabFullscreen)
    }

    /// Returns the active menu request ID when scroll outside the popup should
    /// dismiss it (`MenuPresenter::ContextMenuGeneration`, `menu_presenter.cpp:237-256`).
    #[must_use]
    pub(super) const fn menu_scroll_dismissible(&self) -> Option<NonZeroU32> {
        let Some(id) = self.menu_id else {
            return None;
        };
        let Some(kind) = self.menu_kind else {
            return None;
        };
        if matches!(
            kind,
            MenuKind::Tab
                | MenuKind::Sidebar
                | MenuKind::SidebarLayout
                | MenuKind::Space
                | MenuKind::Page
                | MenuKind::SiteData
                | MenuKind::Action
                | MenuKind::Download
                | MenuKind::LibraryItem
        ) {
            Some(id)
        } else {
            None
        }
    }

    /// Records the chrome's measured controls inside the move areas.
    pub(super) fn set_caption_controls(&mut self, controls: Option<&[Rect]>) {
        let unchanged = match (&self.caption_controls, controls) {
            (None, None) => true,
            (Some(current), Some(next)) => current.as_slice() == next,
            _ => false,
        };
        if unchanged {
            return;
        }
        match controls {
            Some(next) => {
                let current = self.caption_controls.get_or_insert_with(Vec::new);
                current.clear();
                current.extend_from_slice(next);
            }
            None => self.caption_controls = None,
        }
        self.caption_input_stale = true;
        self.refresh_drag_regions();
    }

    /// Records where the joined toolbar's window buttons take the pointer.
    pub(super) fn set_window_buttons(&mut self, targets: WindowButtonTargets) {
        if self.window_buttons != targets {
            self.window_buttons = targets;
            self.caption_input_stale = true;
        }
    }

    /// Minimize, maximize and close, empty unless the toolbar shows them.
    #[must_use]
    pub(super) fn window_buttons(&self) -> WindowButtonTargets {
        if self.joined_captions() {
            self.window_buttons
        } else {
            WindowButtonTargets::default()
        }
    }

    #[must_use]
    pub(super) const fn caption_input_stale(&self) -> bool {
        self.caption_input_stale
    }

    /// The title bar has read the current controls and buttons.
    pub(super) const fn caption_input_synced(&mut self) {
        self.caption_input_stale = false;
    }

    #[must_use]
    pub(super) fn caption_controls(&self) -> Option<&[Rect]> {
        self.caption_controls.as_deref()
    }

    pub(super) fn record_native_titlebar(&mut self, metrics: NativeTitleBarMetrics) {
        if self.native_titlebar == metrics {
            return;
        }
        self.native_titlebar = metrics;
        self.recompute_layout_snapshot();
    }

    #[must_use]
    pub(super) const fn caption_blocked(&self) -> bool {
        self.command_bar_open
            || self.library_open
            || self.editor_open
            || self.modal_open
            || self.menu_id.is_some()
    }

    #[must_use]
    pub(super) fn has_focus_target(&self, target: AnchorTarget) -> bool {
        match target {
            AnchorTarget::Element(_) => true,
            AnchorTarget::Action(id) => self.actions.contains(&id),
            AnchorTarget::Tab(id) => self
                .tabs
                .get(&id)
                .is_some_and(|space| *space == self.active_space),
        }
    }

    /// Maps a host focus target onto the currently visible chrome surface that
    /// hosts it (`ShellView::TryNativeFocus`, `shell_view.cpp:1672-1690`).
    #[must_use]
    pub(super) fn surface_for_focus_target(&self, target: AnchorTarget) -> Option<ChromeSurface> {
        if !self.presented || (!self.layout.sidebar_visible && !self.layout.toolbar_visible) {
            return None;
        }
        let sidebar = if self.layout.sidebar_overlays {
            ChromeSurface::SidebarReveal
        } else {
            ChromeSurface::Sidebar
        };
        let sidebar_visible = self.layout.sidebar_visible
            && (!self.layout.sidebar_overlays || !self.layout.sidebar_island.is_empty());
        let toolbar = if self.layout.toolbar_overlays {
            ChromeSurface::ToolbarReveal
        } else {
            ChromeSurface::Toolbar
        };
        let toolbar_visible = self.layout.toolbar_visible
            && (!self.layout.toolbar_overlays || !self.layout.toolbar_island.is_empty());

        let prefer_sidebar = match target {
            AnchorTarget::Element(
                Element::Sidebar | Element::Create | Element::Library | Element::Workspace,
            ) => true,
            AnchorTarget::Tab(_) => self.layout.tabs == TabLayout::Vertical,
            AnchorTarget::Element(
                Element::Address
                | Element::SecurityChip
                | Element::Back
                | Element::Forward
                | Element::Reload
                | Element::NewTab
                | Element::AppMenu
                | Element::Toolbar
                | Element::SidebarToggle
                | Element::CompactMode,
            )
            | AnchorTarget::Action(_) => false,
        };

        if prefer_sidebar {
            if sidebar_visible {
                Some(sidebar)
            } else if toolbar_visible {
                Some(toolbar)
            } else {
                None
            }
        } else if toolbar_visible {
            Some(toolbar)
        } else if sidebar_visible {
            Some(sidebar)
        } else {
            None
        }
    }

    #[must_use]
    pub(super) fn has_editor_space(&self, space: Option<SpaceId>, use_active: bool) -> bool {
        let target = if use_active {
            space.or(self.active_space)
        } else {
            space
        };
        target.is_none_or(|id| self.spaces.contains(&id))
    }

    #[must_use]
    pub(super) fn has_tab(&self, id: TabId) -> bool {
        self.tabs.contains_key(&id)
    }

    /// Whether the browser's sidebar shortcut has a sidebar to act on.
    #[must_use]
    pub(super) fn can_toggle_sidebar(&self) -> bool {
        !self.sidebar_creating_space && can_override_sidebar(&self.window, &self.prefs)
    }

    fn recompute_layout_snapshot(&mut self) {
        let input = ShellLayoutInput {
            look: self.look,
            system_look: self.system_look,
            sidebar_revealed: self.sidebar_revealed,
            toolbar_revealed: self.toolbar_revealed,
            native_titlebar: self.native_titlebar,
            tab_count: self.tab_count,
            show_shadows: self.show_shadows,
            quick_address_only: self.quick_address_only,
            sidebar_visibility: self.sidebar_visibility,
            sidebar_creating_space: self.sidebar_creating_space,
        };
        self.layout = compute_layout(&self.window, &self.prefs, input);
        frame_page(&mut self.layout, &self.window, &self.prefs, self.page);
        self.refresh_drag_regions();
    }

    /// Move areas minus measured controls, as `NativeFrame::Update`
    /// (`native_frame.cpp:180-193`, `shell_view.cpp:4237-4238`). The caption
    /// strip joins them only while presented. Until the chrome has published
    /// its controls, only the caption strip moves the window, so no control
    /// is ever under a caption.
    ///
    /// Setup replaces them with one strip along the top of the client, minus
    /// its card (`shell_view.cpp:4226-4236`).
    fn refresh_drag_regions(&mut self) {
        self.drag_candidates.clear();
        if let Some(cover) = self.onboarding {
            let client = self.window.client;
            let height = self
                .layout
                .native_titlebar
                .height
                .max(window::DRAG_STRIP_HEIGHT);
            self.drag_candidates.push(Rect {
                height: height.min(client.height),
                ..client
            });
            let regions = self
                .drag_builder
                .update(&self.drag_candidates, &[cover.card]);
            self.effective_drag_regions.clear();
            self.effective_drag_regions.extend_from_slice(regions);
            return;
        }
        let controls: &[Rect] = if let Some(controls) = &self.caption_controls {
            self.drag_candidates
                .extend_from_slice(self.layout.drag_area());
            controls
        } else {
            static WARNED: AtomicBool = AtomicBool::new(false);
            if !WARNED.swap(true, Ordering::Relaxed) {
                log::debug!("frame: chrome caption controls not published; move areas fail closed");
            }
            &[]
        };
        if self.presented && !self.layout.caption_strip.is_empty() {
            self.drag_candidates.push(self.layout.caption_strip);
        }
        let regions = self.drag_builder.update(&self.drag_candidates, controls);
        self.effective_drag_regions.clear();
        self.effective_drag_regions.extend_from_slice(regions);
    }
}

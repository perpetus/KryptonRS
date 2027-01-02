//! Library intents, browser observation and panel placement.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Instant, SystemTime},
};

use gpui::{App, Bounds, Context, Entity, Pixels, Point, WeakEntity};
use kr_core::{
    core::{
        flags::Flags,
        geometry::Rect,
        ids::{LibraryItemId, SpaceId, TabId},
        result::Result as CoreResult,
    },
    layout::library_panel::{LibraryPanelLayout, library_panel_layout},
    metrics::workspace_swipe::{ACTIVATION_DELTA, AXIS_DOMINANCE, AXIS_LOCK_DELTA},
    model::{
        library::{LibraryCommand, LibrarySection},
        routing::RoutingDraft,
        workspace_editor::WorkspaceEditKind,
        workspace_swipe::{WorkspaceSwipeInput, WorkspaceSwipePhase},
    },
    presentation::library::dates::LibraryCalendar,
    state::{
        store::{
            Changes, LibraryFilterChange, LibraryHistoryFlag, LibraryHistoryQuery, LibraryRequest,
            LibraryVisibility, Store, drag::LibraryTabMove,
        },
        workspace_edit::prepare_workspace_edit,
    },
};

use crate::{
    Browser, ChromeSurface, ShellSession, TextInputSurface,
    library::{PulseSurfaces, motion::LibraryMotion},
    library_calendar,
};

/// Panel geometry shared by the host surface and the panel view.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LibraryPlacement {
    pub(super) layout: LibraryPanelLayout,
    /// Width of the panel's own window, which fits every section. Resizing a
    /// window blanks it for a frame, so it keeps this while the panel shows.
    window_width: f32,
    pub(super) open: bool,
    /// A swipe that may open the panel, before and while it moves it.
    swipe: LibrarySwipe,
    /// Where the panel stood when the swipe took it.
    swipe_from: f32,
}

/// Progress of a gesture that starts on the Space beside the panel's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LibrarySwipe {
    #[default]
    Idle,
    /// It began on the right Space; its axis is not known yet.
    Ready,
    /// It is moving the panel.
    Holding,
}

/// Part of the strip's width a full swipe brings the panel in by.
const SWIPE_FULL: f32 = 0.8;
/// Give past either end of a swipe.
const SWIPE_BAND: f32 = 0.2;
const SWIPE_BAND_RATE: f32 = 0.08;

/// Progress with a little give before the start and after the end.
fn swipe_progress(progress: f32) -> f32 {
    let inside = progress.clamp(0.0, 1.0);
    let past = progress - inside;
    let give = SWIPE_BAND * (1.0 - (-past.abs() * SWIPE_BAND_RATE / SWIPE_BAND).exp());
    inside + give.copysign(past)
}

/// Seconds since the Unix epoch, for date filters and day headings.
pub(crate) fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

impl ShellSession {
    /// Opens or closes the Library from its button.
    pub fn toggle_library(&mut self, cx: &mut Context<Self>) {
        if !self.presented {
            return;
        }
        if !self.store.library().open {
            self.prepare_library(cx);
        }
        self.update_library(cx, Store::toggle_library);
    }

    /// Opens the Library on the section the browser named.
    pub fn show_library(&mut self, section: LibrarySection, cx: &mut Context<Self>) -> CoreResult {
        self.prepare_library(cx);
        let changes = self.store.show_library(section)?;
        self.apply_changes(changes, cx);
        Ok(())
    }

    /// Closes the Library. The panel keeps drawing until its slide ends. One
    /// that a swipe holds halfway slides back too.
    pub fn dismiss_library(&mut self, cx: &mut Context<Self>) {
        if self.library_swiping() {
            self.stop_workspace_swipe(cx);
        }
        self.update_library(cx, Store::dismiss_library);
    }

    /// Opens Routing on a rule supplied by the browser.
    pub fn show_routing_editor(
        &mut self,
        draft: RoutingDraft,
        cx: &mut Context<Self>,
    ) -> CoreResult {
        let update = self.store.show_routing_editor(draft)?;
        self.close_settings(cx);
        self.apply_menu_update(update, cx);
        Ok(())
    }

    fn prepare_library(&mut self, cx: &mut Context<Self>) {
        let capabilities = self.browser.library_capabilities();
        let changes = self.store.set_library_capabilities(capabilities);
        self.apply_changes(changes, cx);
        if self.store.command_bar_open() {
            self.dismiss_address(cx);
        }
        self.dismiss_tab_preview(true, cx);
    }

    pub(crate) fn update_library(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Store) -> Changes,
    ) {
        let changes = edit(&mut self.store);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn set_library_filter(
        &mut self,
        filter: LibraryFilterChange,
        cx: &mut Context<Self>,
    ) {
        self.update_library(cx, |store| store.set_library_filter(filter));
    }

    /// Validates a command, then sends it once this update ends.
    pub(crate) fn run_library_command(
        &mut self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
        cx: &mut Context<Self>,
    ) {
        let (changes, request) = self.store.library_command(section, item, command);
        self.apply_changes(changes, cx);
        self.send_library_request(request, cx);
    }

    pub(crate) fn resolve_library_confirmation(
        &mut self,
        serial: u64,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        let (changes, request) = self.store.resolve_library_confirmation(serial, accepted);
        self.apply_changes(changes, cx);
        self.send_library_request(request, cx);
    }

    fn send_library_request(&self, request: Option<LibraryRequest>, cx: &mut Context<Self>) {
        let Some(request) = request else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.library_command(request.section, request.item, request.command, cx);
        });
    }

    pub(crate) fn set_boost_enabled(
        &self,
        item: LibraryItemId,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.store.accepts_library_item_enabled(item, enabled) {
            return;
        }
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if !browser.set_library_item_enabled(LibrarySection::Boosts, item, enabled, cx) {
                log::warn!("library: the browser rejected a Boost switch");
            }
        });
    }

    /// Loads the next history page when the list nears its end.
    pub(crate) fn load_more_library(&mut self, cx: &mut Context<Self>) {
        let Some((changes, generation)) = self.store.next_library_page() else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            if !browser.load_more_library_history(generation, cx) {
                fail_history(&session, generation, cx);
            }
        });
    }

    /// Asks the browser to save the open route, then closes or marks the form.
    pub(crate) fn save_route(&mut self, draft: RoutingDraft, cx: &mut Context<Self>) {
        if !self.store.accepts_route(&draft) {
            return;
        }
        if !self.store.valid_route(&draft) {
            self.update_library(cx, |store| store.finish_route(&draft, false));
            return;
        }
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            let saved = browser.save_routing_rule(&draft, cx);
            let _closed = session.update(cx, |session, cx| {
                session.update_library(cx, |store| store.finish_route(&draft, saved));
            });
        });
    }

    fn shows_library_spaces(&self) -> bool {
        let library = self.store.library();
        library.open && library.section == LibrarySection::Spaces
    }

    /// Saves a Space's name or icon from its Library card.
    pub(crate) fn edit_library_space(
        &self,
        id: SpaceId,
        name: &str,
        glyph: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.shows_library_spaces() || !self.browser.can_edit_workspaces() {
            return;
        }
        let Some(space) = self.store.workspaces().find(id) else {
            return;
        };
        if space.name == name && space.glyph == glyph {
            return;
        }
        let kind = WorkspaceEditKind::Upsert;
        if let Ok(value) =
            prepare_workspace_edit(kind, Some(space), false, name, glyph, space.color)
        {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.edit_workspace(kind, &value, cx));
        }
    }

    /// Closes the Library, then opens the theme editor for a card's Space.
    pub(crate) fn edit_library_space_theme(&mut self, id: SpaceId, cx: &mut Context<Self>) {
        if !self.shows_library_spaces()
            || self.store.workspaces().find(id).is_none()
            || !self.browser.can_edit_workspace_theme()
        {
            return;
        }
        self.dismiss_library(cx);
        if let Err(error) = self.show_theme_editor(Some(id), cx) {
            log::debug!("library: theme editor unavailable: {error:?}");
        }
    }

    /// Closes the Library, then opens Space creation.
    pub(crate) fn create_library_space(&mut self, cx: &mut Context<Self>) {
        if !self.shows_library_spaces() || !self.browser.can_edit_workspaces() {
            return;
        }
        self.dismiss_library(cx);
        self.show_workspace_editor(None, cx);
    }

    pub(crate) fn move_library_space(
        &mut self,
        space: SpaceId,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(moved) = self.store.library_space_drop(space, index) {
            self.move_space(moved.space, moved.index, cx);
        }
    }

    pub(crate) fn move_library_tab(
        &self,
        tab: TabId,
        space: SpaceId,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.store.library_tab_drop(tab, space, index) else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| match request {
            LibraryTabMove::Active(moved) => {
                browser.move_tab(moved.tab, moved.space, moved.index, cx);
            }
            LibraryTabMove::Background { tab, space, index } => {
                if browser.move_space_tab(tab, space, index, cx).is_err() {
                    log::warn!("library: the browser rejected a tab move");
                }
            }
        });
    }

    /// Whether the Library panel is open.
    #[must_use]
    pub fn library_open(&self) -> bool {
        self.library_placement.open
    }

    /// Whether the panel is on screen because it is open or being swiped in.
    #[must_use]
    pub fn library_shown(&self) -> bool {
        let placement = &self.library_placement;
        placement.open || self.library_swiping()
    }

    /// Frees the closed panel's background picture. The next opening draws it
    /// again.
    pub(crate) fn release_library_backdrop(&mut self, cx: &mut Context<Self>) {
        if !self.library_shown() {
            self.library_backdrop
                .update(cx, |backdrop, cx| backdrop.clear(cx));
        }
    }

    /// Whether a swipe is moving the panel.
    pub(crate) fn library_swiping(&self) -> bool {
        self.library_placement.swipe == LibrarySwipe::Holding
    }

    /// Lets a sideways swipe on the outermost Space pull the panel in. Returns
    /// whether the gesture is the panel's, so it switches no Space.
    pub(super) fn swipe_library(
        &mut self,
        input: WorkspaceSwipeInput,
        strip_width: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let on_right = self.layout.sidebar_on_right;
        // Travel towards the page, which is how far the panel comes in.
        let travel = if on_right {
            input.horizontal
        } else {
            -input.horizontal
        };
        let swipe = self.library_placement.swipe;
        match input.phase {
            WorkspaceSwipePhase::Begin => {
                let spaces = self.store.workspaces().spaces();
                let edge = if on_right {
                    spaces.last()
                } else {
                    spaces.first()
                };
                let ready = self.presented
                    && !self.library_placement.open
                    && edge.is_some_and(|space| space.id == self.store.workspaces().active());
                self.library_placement.swipe = if ready {
                    LibrarySwipe::Ready
                } else {
                    LibrarySwipe::Idle
                };
                false
            }
            WorkspaceSwipePhase::Update => match swipe {
                LibrarySwipe::Idle => false,
                LibrarySwipe::Ready => {
                    let vertical = input.vertical.abs();
                    if travel >= AXIS_LOCK_DELTA && travel >= vertical * AXIS_DOMINANCE {
                        self.hold_library(cx);
                        self.drag_library(travel, strip_width, cx);
                        return true;
                    }
                    if travel.abs().max(vertical) >= AXIS_LOCK_DELTA {
                        self.library_placement.swipe = LibrarySwipe::Idle;
                    }
                    false
                }
                LibrarySwipe::Holding => {
                    self.drag_library(travel, strip_width, cx);
                    true
                }
            },
            WorkspaceSwipePhase::End | WorkspaceSwipePhase::Cancel => {
                self.library_placement.swipe = LibrarySwipe::Idle;
                if swipe != LibrarySwipe::Holding {
                    // A flick that lifted before the panel started to move.
                    let flicked = swipe == LibrarySwipe::Ready
                        && input.phase == WorkspaceSwipePhase::End
                        && travel >= ACTIVATION_DELTA
                        && travel >= input.vertical.abs() * AXIS_DOMINANCE;
                    if flicked {
                        self.toggle_library(cx);
                    }
                    return flicked;
                }
                if input.phase == WorkspaceSwipePhase::End && travel >= ACTIVATION_DELTA {
                    self.toggle_library(cx);
                }
                // Anything that kept it closed sends the panel back. A hidden
                // window draws no frames, so there it rests at once.
                let animate = self.presented && self.resolved_theme(cx).animations_enabled(cx);
                self.library_motion.update(cx, |motion, cx| {
                    if motion.release(animate) {
                        cx.notify();
                    }
                });
                cx.notify();
                true
            }
        }
    }

    /// Places the still closed panel so a swipe can move it.
    fn hold_library(&mut self, cx: &mut Context<Self>) {
        let layout = library_panel_layout(
            &self.layout,
            self.window_state().client,
            self.store.library().section,
            self.store.workspaces().spaces().len(),
        );
        self.library_placement = LibraryPlacement {
            layout,
            window_width: self.library_window_width(layout),
            open: false,
            swipe: LibrarySwipe::Holding,
            // A panel still on its way out is caught where it is.
            swipe_from: self.library_motion.read(cx).progress().clamp(0.0, 1.0),
        };
        self.library_motion.update(cx, |motion, _| {
            motion.set_width(layout.bounds.width, false);
        });
        self.sync_theme_ink_and_backdrops(cx);
        cx.notify();
    }

    fn drag_library(&self, travel: f32, strip_width: f32, cx: &mut Context<Self>) {
        let progress = swipe_progress(
            self.library_placement.swipe_from + travel / strip_width.max(1.0) * SWIPE_FULL,
        );
        self.library_motion.update(cx, |motion, cx| {
            motion.hold(progress, Instant::now());
            cx.notify();
        });
    }

    /// Width of a window that `layout` and every other section fit in.
    fn library_window_width(&self, layout: LibraryPanelLayout) -> f32 {
        let widest = library_panel_layout(
            &self.layout,
            self.window_state().client,
            LibrarySection::Spaces,
            self.store.workspaces().spaces().len(),
        );
        widest.bounds.width.max(layout.bounds.width)
    }

    /// The part of the client area the panel covers once it has come to rest.
    /// Its window can reach further, and gives what lies past this to the page.
    #[must_use]
    pub fn library_bounds(&self) -> Rect {
        self.library_placement.layout.bounds
    }

    /// The client area of the panel's window.
    #[must_use]
    pub fn library_region(&self) -> Rect {
        let placement = &self.library_placement;
        let mut region = placement.layout.bounds;
        let extra = placement.window_width - region.width;
        if extra > 0.0 {
            region.width += extra;
            if placement.layout.on_right {
                region.x -= extra;
            }
        }
        region
    }

    /// Whether `space` has its own theme, and the grain it asks for.
    pub(crate) fn space_texture(&self, space: SpaceId) -> f32 {
        self.store
            .themes()
            .theme_for(Some(space), self.store.onboarding())
            .map_or(0.0, |theme| theme.texture)
    }

    /// Chrome colours over `space`'s own theme, for its Library card.
    pub(crate) fn space_ink(&self, space: SpaceId, cx: &App) -> kr_ui::ChromeInk {
        let theme = self.resolved_theme(cx);
        if theme.system.high_contrast || self.store.window().theme.incognito {
            return theme.chrome_ink;
        }
        let surface = self
            .store
            .themes()
            .theme_for(Some(space), self.store.onboarding())
            .filter(|value| value.customized && value.point_count > 0)
            .and_then(|value| {
                let primary = value.points.first()?.color;
                Some((
                    crate::chrome::backdrop::core_color_to_rgba(primary),
                    value.opacity,
                ))
            });
        theme
            .clone()
            .with_workspace_surface(surface, false)
            .chrome_ink
    }

    /// The slide shared by the panel and the sidebar beneath it.
    pub(crate) fn library_motion(&self) -> Entity<LibraryMotion> {
        self.library_motion.clone()
    }

    pub(crate) const fn library_layout(&self) -> LibraryPanelLayout {
        self.library_placement.layout
    }

    /// Records where the panel's content sits in its own window.
    pub(crate) fn library_origin(&self) -> Rc<Cell<Point<Pixels>>> {
        Rc::clone(&self.library_origin)
    }

    /// The compositor surfaces of the media card. They outlive the panel's
    /// view, which is dropped when idle, and are reused by the next one.
    pub(crate) fn library_pulse_surfaces(&self) -> PulseSurfaces {
        Rc::clone(&self.library_pulse_surfaces)
    }

    /// Converts bounds in the panel's window to frame-client DIPs.
    pub(crate) fn library_bounds_to_frame(&self, bounds: Bounds<Pixels>) -> Rect {
        let origin = self.library_origin.get();
        let panel = self.library_placement.layout.bounds;
        Rect {
            x: panel.x + f32::from(bounds.origin.x - origin.x),
            y: panel.y + f32::from(bounds.origin.y - origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        }
    }

    /// Tracks the panel's open state, size and browser observation. Every
    /// store change passes through here, so no path can skip a notification.
    pub(super) fn reconcile_library(&mut self, cx: &mut Context<Self>) {
        self.place_library(cx);
        let visibility = self.store.take_library_visibility();
        let query = self.store.take_library_history_query(
            library_calendar(cx).map(|calendar| -> &dyn LibraryCalendar { calendar }),
            now_unix_seconds(),
        );
        if visibility.is_none() && query.is_none() {
            return;
        }
        if visibility.is_some_and(|change| change.hidden == Some(LibrarySection::Media)) {
            self.forget_media_view();
        }
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| report_library(&*browser, &session, visibility, query, cx));
    }

    fn place_library(&mut self, cx: &mut Context<Self>) {
        let library = self.store.library();
        let open = library.open && self.presented;
        let was_open = self.library_placement.open;
        if !open && !was_open {
            return;
        }
        // A closing panel keeps its last size while it slides out.
        let layout = if open {
            library_panel_layout(
                &self.layout,
                self.window_state().client,
                library.section,
                self.store.workspaces().spaces().len(),
            )
        } else {
            self.library_placement.layout
        };
        let window_width = if open {
            self.library_window_width(layout)
        } else {
            self.library_placement.window_width
        };
        if open == was_open
            && layout == self.library_placement.layout
            && window_width.to_bits() == self.library_placement.window_width.to_bits()
        {
            return;
        }
        self.library_placement = LibraryPlacement {
            layout,
            window_width,
            open,
            swipe: LibrarySwipe::Idle,
            swipe_from: 0.0,
        };
        if was_open && !open {
            self.release_text_input(TextInputSurface::Chrome(ChromeSurface::Library), cx);
        }
        let animate = self.resolved_theme(cx).animations_enabled(cx);
        self.library_motion.update(cx, |motion, cx| {
            let opened = motion.set_open(open, animate);
            let resized = motion.set_width(layout.bounds.width, animate);
            if opened || resized {
                cx.notify();
            }
        });
        self.sync_theme_ink_and_backdrops(cx);
        self.sidebar_signal.update(cx, |_, cx| cx.notify());
        cx.notify();
    }
}

fn report_library(
    browser: &dyn Browser,
    session: &WeakEntity<ShellSession>,
    visibility: Option<LibraryVisibility>,
    query: Option<LibraryHistoryQuery>,
    cx: &mut App,
) {
    if let Some(visibility) = visibility {
        if let Some(section) = visibility.hidden {
            browser.library_visibility_changed(section, false, cx);
        }
        if let Some(section) = visibility.shown {
            browser.library_visibility_changed(section, true, cx);
        }
    }
    if let Some(query) = query
        && !browser.set_library_history_query(&query, cx)
    {
        fail_history(session, query.generation, cx);
    }
}

fn fail_history(session: &WeakEntity<ShellSession>, generation: u64, cx: &mut App) {
    let _failed = session.update(cx, |session, cx| {
        let site = session.store.library().history.site.clone();
        session.update_library(cx, |store| {
            store.set_library_history_state(
                generation,
                Flags::from(LibraryHistoryFlag::Failed),
                &site,
            )
        });
    });
}

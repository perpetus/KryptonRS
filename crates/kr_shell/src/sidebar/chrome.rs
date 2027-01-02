//! Vertical sidebar chrome: workspace header, Essentials grid, virtualized
//! folders + pinned + Today tab list with drag/drop, Library sprite button,
//! workspace swipe gesture, footer Space strip with horizontal scroll, and
//! Create trigger (ported from `sidebar_chrome.cpp:87-563`, `tab_list_drag.cpp`,
//! `favorites_grid.cpp`, and `workspace_gesture.cpp`).

mod drag_page;
mod drag_rows;
mod drag_spaces;
mod keyboard;
mod selection;

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Edges, Entity, Font, FontWeight, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point as GpuiPoint, Render, Rgba, Role,
    ScrollEvent, ScrollHandle, SharedString, Subscription, UniformListScrollHandle, WeakEntity,
    Window, WindowId, canvas, div, point, px, uniform_list,
};
use kr_core::{
    core::{
        geometry::Point,
        ids::{FolderId, SpaceId, TabId},
    },
    layout::shell_layout::ShellLayout,
    metrics::sidebar as sidebar_metrics,
    model::{
        appearance::AppearanceFlag,
        folder::{FolderCommand, FolderCommandKind, LiveFolderProvider},
        folder_order::{FolderChild, merge_children, subfolders_in_order},
        layout::ToolbarLayout,
        menu::{MenuKind, SidebarZone},
        multi_page::split::MAX_SPLIT_MEMBERS,
        tab_drop::TabDropSection,
        tabs::TabFlag,
        window::{AnchorTarget, Element, WindowFlag},
    },
    presentation::{
        folder_guides::FolderGuides,
        folders::{FolderRowKind, folder_row_inset},
        tabs::{TabSections, gray_sleeping_tabs},
    },
    state::store::{WorkspaceSwipe, drag::TabDrop},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, FadeTextCache, FocusStop, HoverFill, Icon, IconButton, IconRole,
    IconSurface, IconView, LiveFolderProviderKind, Sprite, SpriteIcon, Theme,
    color::rgba_to_u8,
    tokens::{
        chrome::{ICON_PACKS, NARROW_RAIL_SPACE_GLYPH, SINGLE_SIDEBAR, SLEEPING_TAB_OPACITY},
        library::LIBRARY,
        motion::WORKSPACE_BLEND_MS,
        tabs::FOLDER,
    },
};

use crate::{
    Browser, DirtySignal, ShellHost, ShellSession,
    chrome::{
        backdrop::core_color_to_rgba,
        caption_controls::{
            CaptionControlsCollector, create_anchor_probe, schedule_caption_publish,
            workspace_anchor_probe,
        },
        host_anchors::host_anchor_probe,
    },
    drag_threshold_px,
    header::render_single_sidebar_header,
    session::TabDetails,
    sidebar::{
        clear_tabs::ClearTabsRow,
        drop_publication::Destination,
        favorites_grid::FavoritesGridState,
        folder_guides::folder_guide_lines,
        row_exit::FolderArtwork,
        row_faces::{StillDivider, new_tab_icon, new_tab_label, new_tab_layout, pinned_heading},
        row_motion::{DropUpdate, RowMotion},
        space_slide::{ListLayout, SpaceSlide},
        space_strip::SpaceStrip,
        tab_audio::TabAudio,
        tab_drag::{
            DisplayedRow, DragPhase, DragPressInfo, DragSlotKey, DragSource, DropTarget,
            TabDragState, edge_scroll_delta, folder_child_index, folder_order_at,
            gpui_bounds_to_rect, neighbours_at, render_drag_overlay,
            scroll_anchor::DropScrollAnchor,
            section_at,
            split_preview::{PreviewLook, SplitPreviews},
        },
        tab_row::{SplitPaneView, TabRow, middle_only, render_site_icon},
        transfer_motion::{self, SlotKind, Transfer},
        workspace_swipe::WorkspaceSwipeController,
    },
    workspace::{
        creation_motion::AddressFade, popup::glyph_font_family,
        space_creation::SidebarSpaceCreation,
    },
};

use self::keyboard::ListKeys;

/// Sidebar entity rendering the Essentials grid, virtualized folder + tab list,
/// workspace swipe gesture, workspace switcher footer, and Library sprite
/// directly from [`ShellSession::store`].
///
/// Embedded inside steady `ChromeSurface::Sidebar` and floating
/// `ChromeSurface::SidebarReveal` surfaces so both share identical state and
/// notify narrowly on tab or space updates.
pub(crate) struct SidebarChrome {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    layout: ShellLayout,
    sections: TabSections,
    displayed_rows: Vec<DisplayedRow>,
    /// The folder lines of each displayed row.
    folder_guides: Vec<FolderGuides>,
    favorite_ids: Vec<TabId>,
    favorites: FavoritesGridState,
    favorites_bounds_cell: Rc<RefCell<Option<Bounds<Pixels>>>>,
    drag: TabDragState,
    /// The list shows another Space than when the drag last looked.
    drag_changed_space: bool,
    split: SplitPreviews,
    escape_subscription: Option<Subscription>,
    activation_subscription: Option<(WindowId, Subscription)>,
    autoscroll_active: bool,
    drop_scroll_anchor: Option<DropScrollAnchor>,
    downloads_clip: Pixels,
    row_motion: RowMotion,
    transfer: Option<Transfer>,
    row_motion_space: Option<SpaceId>,
    space_slide: SpaceSlide,
    /// The divider over the unpinned tabs as it is drawn.
    clear_tabs: Entity<ClearTabsRow>,
    divider_shown: Rc<Cell<StillDivider>>,
    swipe: WorkspaceSwipeController,
    list_scroll: UniformListScrollHandle,
    /// The rows the list last drew.
    drawn_rows: Range<usize>,
    shown_selection: selection::ShownSelection,
    list_keys: ListKeys,
    space_strip: Entity<SpaceStrip>,
    library_sprite: Entity<SpriteIcon>,
    library_hovered: bool,
    hover_width: f32,
    last_sprite_style: Option<([u8; 4], u32, bool, bool)>,
    title_fade: FadeTextCache,
    address_fade: FadeTextCache,
    creation_address_fade: AddressFade,
    space_creation: Entity<SidebarSpaceCreation>,
    caption_controls: Rc<RefCell<CaptionControlsCollector>>,
    /// The New Tab row's menu button, measured for its anchor.
    tab_menu_bounds: Rc<Cell<Bounds<Pixels>>>,
    _signal_subscription: Subscription,
    _details_subscription: Subscription,
    _editors_subscription: Subscription,
}

impl SidebarChrome {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        editors_signal: &Entity<DirtySignal>,
        caption_controls: Rc<RefCell<CaptionControlsCollector>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let library_sprite =
            cx.new(|_| SpriteIcon::new(Sprite::Library, LIBRARY.button_sprite_tile));
        let space_creation =
            cx.new(|cx| SidebarSpaceCreation::new(session.clone(), Rc::clone(&browser), host, cx));
        let space_creation_release = space_creation.clone();
        cx.on_release(move |_, cx| {
            space_creation_release.update(cx, |sc, cx| sc.destroy(cx));
        })
        .detach();
        let space_strip =
            cx.new(|cx| SpaceStrip::new(session.clone(), Rc::clone(&browser), signal, cx));
        let divider_shown = Rc::<Cell<StillDivider>>::default();
        let clear_tabs =
            cx.new(|cx| ClearTabsRow::new(session.clone(), Rc::clone(&divider_shown), signal, cx));
        let signal_subscription = cx.observe(signal, |this, _, cx| {
            this.sync_from_store(cx);
            cx.notify();
        });
        let details_subscription = cx.subscribe(signal, |this, _, TabDetails(tab), cx| {
            if this.draws_tab(*tab, cx) {
                cx.notify();
            }
        });
        let editors_subscription = cx.observe(editors_signal, |this, _, cx| {
            this.space_creation
                .update(cx, SidebarSpaceCreation::sync_from_store);
            cx.notify();
        });
        Self {
            session,
            browser,
            layout: ShellLayout::default(),
            sections: TabSections::default(),
            displayed_rows: Vec::new(),
            folder_guides: Vec::new(),
            favorite_ids: Vec::new(),
            favorites: FavoritesGridState::default(),
            favorites_bounds_cell: Rc::new(RefCell::new(None)),
            drag: TabDragState::new(false),
            drag_changed_space: false,
            split: SplitPreviews::default(),
            escape_subscription: None,
            activation_subscription: None,
            autoscroll_active: false,
            drop_scroll_anchor: None,
            downloads_clip: Pixels::ZERO,
            row_motion: RowMotion::default(),
            transfer: None,
            row_motion_space: None,
            space_slide: SpaceSlide::default(),
            clear_tabs,
            divider_shown,
            swipe: WorkspaceSwipeController::default(),
            list_scroll: UniformListScrollHandle::new(),
            drawn_rows: 0..0,
            shown_selection: selection::ShownSelection::default(),
            list_keys: ListKeys::new(cx),
            space_strip,
            library_sprite,
            library_hovered: false,
            hover_width: -1.0,
            last_sprite_style: None,
            title_fade: FadeTextCache::with_capacity(256),
            address_fade: FadeTextCache::with_capacity(2),
            creation_address_fade: AddressFade::default(),
            space_creation,
            caption_controls,
            tab_menu_bounds: Rc::default(),
            _signal_subscription: signal_subscription,
            _details_subscription: details_subscription,
            _editors_subscription: editors_subscription,
        }
    }

    #[must_use]
    pub(crate) fn library_sprite(&self) -> Entity<SpriteIcon> {
        self.library_sprite.clone()
    }

    pub(crate) fn leave_space_creation_text(&self, cx: &mut Context<Self>) {
        self.space_creation
            .update(cx, SidebarSpaceCreation::leave_typing);
    }

    /// Whether something this view last drew shows `tab`.
    fn draws_tab(&self, tab: TabId, cx: &App) -> bool {
        self.favorite_ids.contains(&tab)
            || self.drag.is_active()
            || self.drag.shows_ghost()
            || self.transfer.is_some()
            || self
                .displayed_rows
                .get(self.drawn_rows.clone())
                .is_none_or(|rows| rows.iter().any(|row| row.tab_id() == Some(tab)))
            // A row of a split shows every tab in it.
            || self.session.upgrade().is_some_and(|session| {
                let store = session.read(cx).store();
                store.multi_page().split_for_tab(tab).is_some()
            })
    }

    fn request(&self, cx: &mut Context<Self>, call: impl FnOnce(&dyn Browser, &mut App) + 'static) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| call(browser.as_ref(), cx));
    }

    fn with_session(
        &self,
        cx: &mut Context<Self>,
        call: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>),
    ) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, call);
        }
    }

    /// Cancels any active drag without requesting or holding focus
    /// (`tab_list_drag.cpp:852-885`, AGENTS focus rule 9).
    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if !self.drag.is_active() && !self.drag.shows_ghost() {
            return;
        }
        let was_dragging = self.drag.is_dragging();
        self.row_motion.supersede_drop();
        self.favorites.finish_without_tile(cx.theme(), true);
        self.escape_subscription = None;
        self.autoscroll_active = false;
        self.drag.leave_page(&self.browser, cx);
        self.drag.clear();
        self.relist(cx);
        self.follow_split(cx);
        if was_dragging {
            let theme = cx.theme().clone();
            let animate = theme.animations_enabled(cx);
            self.favorites.end_drag(false, &theme, animate);
        }
        cx.notify();
    }

    /// Rebuilds the reused `TabSections`, `displayed_rows`, and `FavoritesGridState`
    /// from [`ShellSession::store`], cancelling an active drag if its dragged
    /// item disappeared or the window deactivated / hid (`tab_list_drag.cpp:413-419`).
    fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let now = Instant::now();
        let scroll = self.list_scroll.0.borrow().base_handle.clone();
        let animate = cx.theme().animations_enabled(cx);
        if animate {
            self.row_motion
                .before_publication(&self.displayed_rows, &scroll, now);
        }
        let transfer_start = self.published_transfer(&session_entity, &scroll, animate, now, cx);
        let previous_drag_anchor = self
            .drag
            .source
            .filter(|_| self.drag.is_dragging())
            .and_then(|source| self.capture_drop_scroll(source, cx));
        let (window_active, presented, dragged_missing, active_space, leaving) = {
            let session = session_entity.read(cx);
            self.layout = session.sidebar_layout();
            let store = session.store();
            let active_space = store.workspaces().active();
            self.sections.rebuild(
                store.tabs(),
                store.folders(),
                store.multi_page(),
                active_space,
                self.layout.tabs,
            );

            self.favorite_ids.clear();
            self.favorite_ids
                .extend(self.sections.favorites().iter().map(|r| r.id));

            let landed = self.row_motion.landed(store, now);
            self.show_rows(store, landed);

            let missing = match self.drag.source {
                Some(DragSource::Tab(id) | DragSource::Essential(id)) => {
                    store.tabs().find(id).is_none()
                }
                Some(DragSource::Folder(id)) => store.folders().find(id).is_none(),
                None => false,
            };
            (
                store.window().window.flags.has(WindowFlag::Active),
                session.presented(),
                missing,
                active_space,
                !session.layout().sidebar_visible,
            )
        };

        if window_active && presented {
            let scroll = self.list_scroll.0.borrow().base_handle.clone();
            if let Some(anchor) = previous_drag_anchor {
                anchor.hold(&self.displayed_rows, &scroll, active_space);
            } else if self
                .drop_scroll_anchor
                .as_ref()
                .is_some_and(|anchor| anchor.apply(&self.displayed_rows, &scroll, active_space))
            {
                self.drop_scroll_anchor = None;
            }
        } else {
            self.drop_scroll_anchor = None;
        }

        if self.row_motion_space != active_space {
            let animate = animate && window_active && presented;
            self.slide_to_space(active_space, &scroll, animate, now, cx);
            if self.drag.is_dragging() {
                self.drag.space_changed();
                self.drag.target = DropTarget::None;
                self.drag_changed_space = true;
            }
        }

        let drop_update =
            if animate && window_active && presented && self.row_motion_space == active_space {
                self.row_motion.publish(
                    &self.displayed_rows,
                    &scroll,
                    session_entity.read(cx).store(),
                    cx.theme(),
                    now,
                )
            } else {
                self.row_motion.stop();
                DropUpdate::Resolved
            };
        if self.row_motion_space != active_space || !animate || !presented {
            self.transfer = None;
        } else if let Some((id, from, bounds)) = transfer_start {
            self.transfer = Some(Transfer::new(
                id,
                from,
                bounds,
                self.transfer.as_ref(),
                cx.theme(),
            ));
            self.row_motion.relinquish_tab(id);
        } else if self.transfer.as_ref().is_some_and(|transfer| {
            session_entity
                .read(cx)
                .store()
                .tabs()
                .find(transfer.id)
                .is_none()
        }) {
            self.transfer = None;
        }
        self.row_motion_space = active_space;
        self.show_new_selection(session_entity.read(cx));

        self.drag
            .recorder
            .borrow_mut()
            .retain_below(self.displayed_rows.len());

        if let Some(bounds) = *self.favorites_bounds_cell.borrow() {
            self.favorites.set_bounds(bounds);
        }
        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        let fav_removed = self
            .favorites
            .sync(&self.favorite_ids, &self.layout, &theme, animate);
        match drop_update {
            DropUpdate::Unresolved => {}
            DropUpdate::Resolved => {
                self.drag.release_drop_ghost();
                self.split.clear();
                self.favorites.finish_without_tile(&theme, animate);
            }
            DropUpdate::Essential(id, origin) => self.favorites.accept_tile(id, origin),
        }

        let sidebar_width = self.layout.sidebar.width;
        if (sidebar_width - self.hover_width).abs() > 0.5 {
            self.hover_width = sidebar_width;
            let default_width = self.layout.look.metrics().sidebar_default_width;
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.set_tab_preview_delay(
                        sidebar_width,
                        sidebar_metrics::COLLAPSED_WIDTH,
                        default_width,
                        cx,
                    );
                });
            });
        }

        if (self.drag.is_active() || self.drag.shows_ghost())
            && (leaving || !window_active || !presented || dragged_missing || fav_removed)
        {
            self.cancel_drag(cx);
        }
    }

    /// Moves the old Space's list out and the new one in after a click on its
    /// icon. Every other way to a Space changes the list at once.
    fn slide_to_space(
        &mut self,
        space: Option<SpaceId>,
        scroll: &ScrollHandle,
        animate: bool,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        let clicked = self
            .space_strip
            .update(cx, |strip, _| strip.take_clicked())
            .is_some_and(|clicked| Some(clicked) == space);
        let from_right = self.session.upgrade().and_then(|session| {
            let store = session.read(cx).store();
            let place = |space: Option<SpaceId>| {
                let spaces = store.workspaces().spaces();
                spaces.iter().position(|other| other.id == space)
            };
            let after = place(space)? > place(self.row_motion_space)?;
            Some(after != store.window().right_to_left)
        });
        let Some(((from_right, row), true)) = from_right
            .zip(scroll.bounds_for_item(0))
            .zip(Some(clicked && animate))
        else {
            self.space_slide.stop();
            return;
        };
        let list = scroll.bounds();
        let rows = self
            .row_motion
            .take_shown(list.origin, self.divider_shown.get());
        self.space_slide.start(
            rows,
            ListLayout {
                width: list.size.width,
                row_height: row.size.height,
                icon_only: self.layout.sidebar_icon_only,
            },
            from_right,
            cx.theme().duration(WORKSPACE_BLEND_MS),
            now,
        );
    }

    fn published_transfer(
        &self,
        session: &Entity<ShellSession>,
        scroll: &ScrollHandle,
        animate: bool,
        now: Instant,
        cx: &App,
    ) -> Option<(TabId, SlotKind, Bounds<Pixels>)> {
        let model = session.read(cx);
        let store = model.store();
        if !animate
            || self.drag.shows_ghost()
            || self.layout.sidebar_icon_only
            || !model.presented()
            || self.row_motion_space != store.workspaces().active()
        {
            return None;
        }
        let theme = cx.theme();
        self.favorite_ids
            .iter()
            .find_map(|id| {
                let tab = store.tabs().find(*id)?;
                if tab.flags.has(TabFlag::Favorite) {
                    return None;
                }
                let mut bounds = self.favorites.tile_bounds(*id, theme)?;
                let (x, y, _) = self.favorites.sample_offset(*id, now);
                bounds.origin += point(px(x), px(y));
                Some((*id, SlotKind::Essential, bounds))
            })
            .or_else(|| {
                self.row_motion
                    .promoted_tab(
                        store,
                        scroll.bounds().size.width,
                        theme.resolve_row_height(theme.spacing.tab_height),
                    )
                    .map(|(id, bounds)| (id, SlotKind::Row, bounds))
            })
    }

    fn dismiss_tab_preview(&self, cx: &mut Context<Self>) {
        if let Some(session) = self.session.upgrade() {
            cx.defer(move |cx| {
                session.update(cx, |s, cx| s.dismiss_tab_preview(true, cx));
            });
        }
    }

    fn capture_drop_scroll(&self, source: DragSource, cx: &App) -> Option<DropScrollAnchor> {
        let session = self.session.upgrade()?;
        let space = session.read(cx).store().workspaces().active();
        let scroll = self.list_scroll.0.borrow().base_handle.clone();
        DropScrollAnchor::capture(&self.displayed_rows, &scroll, source, space)
    }

    fn arm_drag_press(&mut self, info: DragPressInfo, cx: &mut Context<Self>) {
        if self.transfer.as_ref().is_some_and(|transfer| {
            !matches!(info.source, DragSource::Tab(id) | DragSource::Essential(id) if transfer.id == id)
        }) {
            self.transfer = None;
        }
        self.drop_scroll_anchor = None;
        let interrupted_drop = self.row_motion.waiting_for_drop();
        self.row_motion.supersede_drop();
        self.favorites.finish_without_tile(cx.theme(), true);
        self.dismiss_tab_preview(cx);
        self.drag.press(info);
        if interrupted_drop {
            self.relist(cx);
            self.follow_split(cx);
        }
        cx.notify();
    }

    fn begin_drag(&mut self, pointer: GpuiPoint<Pixels>, cx: &mut Context<Self>) {
        let Some(source) = self.drag.source else {
            self.drag.clear();
            return;
        };
        self.transfer = None;
        self.dismiss_tab_preview(cx);
        self.drag.begin(pointer);

        let theme = cx.theme().clone();
        if !matches!(source, DragSource::Folder(_)) {
            let dragged_essential = match source {
                DragSource::Essential(id) => Some(id),
                DragSource::Tab(_) | DragSource::Folder(_) => None,
            };
            let accepts_tabs = matches!(source, DragSource::Tab(_));
            self.favorites
                .begin_drag(dragged_essential, accepts_tabs, &theme);
        }

        // Escape consumes the keystroke before hand-back and cancels drag
        // without stealing keyboard focus (`shell_view.cpp:1313`,
        // `tab_list_drag.cpp:19-22`).
        let weak = cx.entity().downgrade();
        self.escape_subscription = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                drop(weak.update(cx, |this, cx| {
                    this.escape_subscription = None;
                    this.autoscroll_active = false;
                    let theme = cx.theme();
                    let animate = theme.animations_enabled(cx);
                    this.favorites.end_drag(false, theme, animate);
                    this.drag.leave_page(&this.browser, cx);
                    this.return_drag_to_source(window, cx);
                    cx.notify();
                }));
            }
        }));
    }

    fn on_drag_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.drag.is_active() {
            return;
        }
        if !event.dragging() {
            // Release happened elsewhere (`tab_list_drag.cpp:219-223`).
            self.cancel_drag(cx);
            return;
        }

        let starting = self.drag.phase == DragPhase::Pressed;
        if starting {
            let threshold = drag_threshold_px(cx);
            if !self
                .drag
                .past_threshold(event.position, window.scale_factor(), threshold)
            {
                return;
            }
            self.begin_drag(event.position, cx);
        }

        let previous = (self.drag.target, self.drag.shape);
        self.drag.pointer = event.position;
        self.update_drag_target(window, cx);
        self.offer_to_page(window, cx);
        self.follow_side(window, cx);
        let retained = self.drag.move_ghost(window, cx);
        self.maybe_step_autoscroll(window, cx);
        if starting || !retained || previous != (self.drag.target, self.drag.shape) {
            cx.notify();
        }
    }

    /// Frame-driven edge autoscroll (`tab_list_drag.cpp:486-504`).
    ///
    /// Schedules `on_next_frame` ONLY while dragging inside an active top/bottom
    /// edge zone AND the list actually moves -> zero idle CPU.
    fn maybe_step_autoscroll(&mut self, window: &Window, cx: &Context<Self>) {
        if !self.drag.is_dragging() {
            self.autoscroll_active = false;
            return;
        }
        let list_bounds = self
            .drag
            .recorder
            .borrow()
            .list_bounds
            .map(gpui_bounds_to_rect);
        let Some(bounds) = list_bounds else {
            self.autoscroll_active = false;
            return;
        };
        let edge_zone = f32::from(cx.theme().spacing.tab_height);
        let delta = edge_scroll_delta(f32::from(self.drag.pointer.y), bounds, edge_zone, false);
        if delta == 0.0 {
            self.autoscroll_active = false;
            return;
        }

        let base = self.list_scroll.0.borrow().base_handle.clone();
        let offset = base.offset();
        let max_y = f32::from(base.max_offset().y).max(0.0);
        let cur_y = f32::from(offset.y);
        let next_y = (cur_y - delta).clamp(-max_y, 0.0);
        if (next_y - cur_y).abs() < 0.1 {
            self.autoscroll_active = false;
            return;
        }
        base.set_offset(point(offset.x, px(next_y)));
        if !self.autoscroll_active {
            self.autoscroll_active = true;
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                drop(weak.update(cx, |this, cx| {
                    this.autoscroll_active = false;
                    if this.drag.is_dragging() {
                        this.update_drag_target(window, cx);
                        this.maybe_step_autoscroll(window, cx);
                        cx.notify();
                    }
                }));
            });
        }
    }

    /// Where a drop line at `position`, drawn at `child_depth`, falls among
    /// `container`'s subfolders and own tabs (`kr_core::model::folder_order`).
    fn child_index_at(
        &self,
        position: usize,
        container: FolderId,
        child_depth: usize,
        dragged: FolderChild,
        cx: &App,
    ) -> Option<usize> {
        let session = self.session.upgrade()?;
        let store = session.read(cx).store();
        let folders = store.folders();
        let mut subfolders = Vec::new();
        subfolders_in_order(folders.folders(), container, &mut subfolders);
        let own_tabs: Vec<TabId> = store
            .tabs()
            .tabs()
            .iter()
            .filter(|tab| kr_core::model::folder_order::is_own_tab(tab, container))
            .map(|tab| tab.id)
            .collect();
        let mut children = Vec::new();
        merge_children(&subfolders, &own_tabs, &mut children);
        Some(folder_child_index(
            position,
            container,
            child_depth,
            dragged,
            &self.displayed_rows,
            &children,
        ))
    }

    fn on_drag_mouse_up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.drag.is_active() {
            return;
        }
        if self.drag.phase == DragPhase::Pressed {
            // Ordinary click; the row or Essential handles it (`tab_list_drag.cpp:263-267`).
            self.drag.clear();
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }

        self.drag.pointer = event.position;
        self.update_drag_target(window, cx);
        if self.drop_on_page(window, cx) {
            return;
        }

        let source = self.drag.source;
        let pane = self.drag.pane;
        let target = self.drag.target;

        // Read drop neighbours/section/folder order from the currently shown
        // state before ending the drag (`tab_list_drag.cpp:280-311`).
        let mut neighbours = (None, None);
        let mut section = TabDropSection::Keep;
        let mut folder_drop: Option<FolderDropIntent> = None;

        if let Some(src) = source {
            match target {
                DropTarget::Essentials { slot } => {
                    neighbours = self.favorites.neighbours(slot);
                    section = TabDropSection::Essentials;
                }
                DropTarget::List {
                    position,
                    folder,
                    depth,
                } => match src {
                    DragSource::Folder(folder_id) => {
                        let order = self.session.upgrade().map_or(0, |s| {
                            folder_order_at(
                                position,
                                folder,
                                folder_id,
                                &self.displayed_rows,
                                s.read(cx).store().folders(),
                            )
                        });
                        let child_index = folder.and_then(|parent| {
                            self.child_index_at(
                                position,
                                parent,
                                depth,
                                FolderChild::Folder(folder_id),
                                cx,
                            )
                        });
                        folder_drop = Some(FolderDropIntent::Reorder {
                            folder: folder_id,
                            parent: folder,
                            index: order,
                            child_index,
                        });
                    }
                    // A line inside a folder places the tab among that
                    // folder's subfolders and tabs (`list_target`).
                    DragSource::Tab(tab_id) | DragSource::Essential(tab_id) => {
                        if let Some(folder) = folder {
                            let tab = pane.unwrap_or(tab_id);
                            folder_drop = Some(FolderDropIntent::MoveTab {
                                tab,
                                folder,
                                child_index: self.child_index_at(
                                    position,
                                    folder,
                                    depth,
                                    FolderChild::Tab(tab),
                                    cx,
                                ),
                            });
                        } else {
                            neighbours = neighbours_at(
                                position,
                                false,
                                0,
                                0,
                                Some(tab_id),
                                pane,
                                &self.displayed_rows,
                            );
                            section = section_at(
                                position,
                                false,
                                0,
                                0,
                                Some(tab_id),
                                &self.displayed_rows,
                            );
                        }
                    }
                },
                DropTarget::Folder { folder } => match src {
                    DragSource::Folder(folder_id) => {
                        folder_drop = Some(FolderDropIntent::Reorder {
                            folder: folder_id,
                            parent: Some(folder),
                            index: 0,
                            child_index: None,
                        });
                    }
                    DragSource::Tab(tab_id) | DragSource::Essential(tab_id) => {
                        folder_drop = Some(FolderDropIntent::MoveTab {
                            tab: pane.unwrap_or(tab_id),
                            folder,
                            child_index: None,
                        });
                    }
                },
                DropTarget::Split { .. } | DropTarget::SplitBlocked { .. } | DropTarget::None => {}
            }
        }

        if matches!(
            target,
            DropTarget::List { .. } | DropTarget::Folder { .. } | DropTarget::Essentials { .. }
        ) {
            self.drop_scroll_anchor =
                source.and_then(|source| self.capture_drop_scroll(source, cx));
        }
        let destination = self.session.upgrade().and_then(|session| {
            let store = session.read(cx).store();
            let destination = match (folder_drop, target, source) {
                (Some(intent), _, _) => intent.destination(),
                (
                    None,
                    DropTarget::List { .. } | DropTarget::Essentials { .. },
                    Some(DragSource::Tab(id) | DragSource::Essential(id)),
                ) => Destination::tab(
                    TabDrop {
                        tab: pane.unwrap_or(id),
                        previous: neighbours.0,
                        next: neighbours.1,
                        section,
                        displayed_space: None,
                    },
                    store,
                ),
                (
                    None,
                    DropTarget::Split { pane: beside, .. },
                    Some(DragSource::Tab(id) | DragSource::Essential(id)),
                ) => Destination::Split {
                    dragged: pane.unwrap_or(id),
                    target: beside,
                },
                _ => return None,
            };
            Some((destination, destination.matches(store)))
        });
        // Dropping a row at its own place takes it back there.
        let stays = self.drag.lifted().is_some() && destination.is_some_and(|(_, there)| there);
        let drop_publication = destination
            .filter(|(_, there)| !there && cx.theme().animations_enabled(cx))
            .and_then(|(destination, _)| {
                let scroll = self.list_scroll.0.borrow().base_handle.clone();
                self.row_motion.await_drop(
                    &self.displayed_rows,
                    &scroll,
                    &self.drag,
                    destination,
                    cx.theme(),
                    Instant::now(),
                )
            });

        let dropped_in_essentials = matches!(target, DropTarget::Essentials { .. });
        self.escape_subscription = None;
        self.autoscroll_active = false;
        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        if stays || matches!(target, DropTarget::None | DropTarget::SplitBlocked { .. }) {
            self.drag.move_ghost(window, cx);
            self.return_drag_to_source(window, cx);
        } else if let Some((generation, lifetime)) = drop_publication {
            self.drag.move_ghost(window, cx);
            self.drag.hold_ghost_for_drop();
            cx.spawn_in(window, async move |weak, cx| {
                cx.background_executor().timer(lifetime).await;
                drop(cx.update(|window, cx| {
                    drop(weak.update(cx, |this, cx| {
                        if this.row_motion.timeout(generation) {
                            this.favorites.finish_without_tile(cx.theme(), true);
                            this.return_drag_to_source(window, cx);
                            cx.notify();
                        }
                    }));
                }));
            })
            .detach();
        } else {
            self.drag.clear();
            self.split.clear();
            self.relist(cx);
        }
        self.favorites.end_drag(
            dropped_in_essentials && drop_publication.is_some(),
            &theme,
            animate,
        );
        cx.notify();

        let Some(src) = source else {
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };

        let dragged_tab = match src {
            DragSource::Tab(id) | DragSource::Essential(id) => Some(pane.unwrap_or(id)),
            DragSource::Folder(_) => None,
        };

        if let DropTarget::Split {
            pane: beside, side, ..
        } = target
            && let Some(tab) = dragged_tab
        {
            session_entity.update(cx, |s, cx| s.drop_tab_to_split(tab, beside, side, cx));
            return;
        }

        let move_tab = matches!(
            target,
            DropTarget::Essentials { .. } | DropTarget::List { .. }
        ) && folder_drop.is_none();

        if let Some(detached_pane) = pane
            && (move_tab || folder_drop.is_some())
        {
            // Detach the dragged split pane first; only issue the tab/folder
            // drop if the host accepted the detach (`tab_list_drag.cpp:319-321`).
            session_entity.update(cx, |s, cx| {
                s.detach_split_pane_then(
                    detached_pane,
                    move |s, cx| {
                        dispatch_drop_intent(
                            s,
                            folder_drop,
                            move_tab,
                            dragged_tab,
                            neighbours,
                            section,
                            cx,
                        );
                    },
                    cx,
                );
            });
            return;
        }

        session_entity.update(cx, |s, cx| {
            dispatch_drop_intent(
                s,
                folder_drop,
                move_tab,
                dragged_tab,
                neighbours,
                section,
                cx,
            );
        });
    }

    pub(crate) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.touch_phase == gpui::TouchPhase::Cancelled {
            self.cancel_drag(cx);
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let enabled = !self.drag.is_dragging()
            && !self.space_strip.read(cx).dragging()
            && session_entity.read(cx).can_swipe_spaces();
        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        let inputs = self.swipe.on_scroll_wheel(event, enabled, animate, &theme);
        if inputs.iter().all(Option::is_none) {
            return;
        }
        let was_displaced = self.swipe.displaced();
        let mut consumed = false;
        let strip_width = self.layout.sidebar.width;
        for input in inputs.into_iter().flatten() {
            let (swipe, holds_panel) = session_entity.update(cx, |s, cx| {
                let swipe = s.handle_workspace_swipe(input, strip_width, cx);
                (swipe, s.library_swiping())
            });
            self.swipe.apply(&swipe, holds_panel, animate, &theme);
            consumed |= swipe.consume;
        }
        let strip_offset = self.swipe.tracking_offset();
        session_entity.update(cx, |s, cx| {
            s.preview_workspace_swipe(strip_offset, consumed, strip_width, cx);
        });
        if consumed {
            cx.stop_propagation();
        }
        // A lift isn't consumed, but it starts the strip's way back.
        if consumed || was_displaced || self.swipe.displaced() {
            cx.notify();
        }
    }

    /// Drops a swipe whose end this sidebar will not hear, because it is
    /// leaving the screen. The session has already let go of it. A Space icon
    /// on its way to a new place goes back too.
    pub(crate) fn stop_swipe(&mut self, cx: &mut Context<Self>) {
        self.space_strip.update(cx, SpaceStrip::cancel);
        let theme = cx.theme().clone();
        if self.swipe.cancel(false, &theme).is_some() {
            self.swipe
                .apply(&WorkspaceSwipe::default(), false, false, &theme);
            cx.notify();
        }
    }

    /// Gives the Library icon the theme's ink. The toolbar that holds the button
    /// calls it too: a hidden sidebar isn't drawn.
    pub(crate) fn sync_library_sprite_colors(&mut self, window: &Window, cx: &mut Context<Self>) {
        let theme = cx.theme();
        let icon_rgba = theme.chrome_ink.icon;
        let icon_color = rgba_to_u8(icon_rgba);
        let dark_glow = matches!(theme.appearance, Appearance::Dark) && !theme.system.high_contrast;
        let scale = window.scale_factor();
        let animations = theme.animations_enabled(cx);
        let style_key = (icon_color, scale.to_bits(), dark_glow, animations);
        if self.last_sprite_style == Some(style_key) {
            return;
        }
        self.last_sprite_style = Some(style_key);
        self.library_sprite.update(cx, |sprite, cx| {
            sprite.set_colors(icon_rgba, icon_rgba, dark_glow, cx);
            if !animations {
                sprite.show_frame(0, cx);
            }
        });
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "GPUI on_hover listener callback signature"
    )]
    fn on_library_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.hover_library(*hovered, cx);
    }

    /// Window-space bounds of the row or Essential tile a title editor anchors
    /// to (`TabList::TabRenameAnchor`, `tab_list.cpp:64-72`).
    pub(crate) fn rename_anchor(
        &self,
        target: crate::session::rename::RenameTarget,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        use crate::session::rename::RenameTarget;
        if let RenameTarget::Tab(tab) = target
            && let Some(tile) = self.favorites.tile_bounds(tab, cx.theme())
        {
            return Some(tile);
        }
        let index = self.displayed_rows.iter().position(|row| match target {
            RenameTarget::Tab(tab) => row.tab_id() == Some(tab),
            RenameTarget::Folder(folder) => row.folder_id() == Some(folder),
        })?;
        let scroll = self.list_scroll.0.borrow().base_handle.clone();
        let mut recorder = self.drag.recorder.borrow_mut();
        let slot = recorder
            .measured_slots(&self.displayed_rows, Some(&scroll))
            .iter()
            .find(|slot| slot.index == index)?;
        let row = self.displayed_rows.get(index)?;
        let offset = self
            .row_motion
            .sample(row.slot_key(), Instant::now())
            .map_or_else(GpuiPoint::default, |pose| pose.offset);
        Some(Bounds::new(
            point(px(slot.bounds.x), px(slot.bounds.y)) + offset,
            gpui::size(px(slot.bounds.width), px(slot.bounds.height)),
        ))
    }

    /// Plays the Library sprite toward its hovered or resting frame. The
    /// sidebar and the horizontal toolbar's Library buttons share the sprite.
    pub(crate) fn hover_library(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.library_hovered == hovered {
            return;
        }
        self.library_hovered = hovered;
        let theme = cx.theme();
        let animations = theme.animations_enabled(cx);
        let duration_ms = theme
            .duration(if hovered {
                LIBRARY.button_hover_ms
            } else {
                LIBRARY.button_unhover_ms
            })
            .as_secs_f32()
            * 1000.0;
        let target = if hovered {
            Sprite::Library.frame_count().saturating_sub(1)
        } else {
            0
        };
        self.library_sprite.update(cx, |sprite, cx| {
            if animations {
                sprite.play_to(target, duration_ms, cx);
            } else {
                sprite.show_frame(0, cx);
            }
        });
    }

    fn render_favorites_grid(&mut self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.favorites.is_visible() {
            return None;
        }
        if let Some(probe) = self.favorites.queue_tile_measurement() {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |this, cx| {
                    if this.favorites.settle_measured_tile(&probe, cx.theme()) {
                        this.drag.release_drop_ghost();
                        cx.notify();
                    }
                }));
            });
        }
        let session_entity = self.session.upgrade()?;
        let session = session_entity.read(cx);
        let store = session.store();
        let tabs_state = store.tabs();
        let containers = store.containers();
        let hide_default = store
            .settings()
            .appearance()
            .flags
            .has(AppearanceFlag::HideDefaultContainerMarkers);
        let gray_sleeping = gray_sleeping_tabs(store.settings().appearance().flags);
        let active_tab = store.multi_page().presented_tab(tabs_state.active());
        let theme = cx.theme();
        let ink = session.control_ink(cx).0;
        let now = Instant::now();
        self.favorites.prune_settled(now);
        let stop = self.tile_stop(session, window);

        let (cell_w, cell_h) = self.favorites.cell_size(theme);
        let total_h = self.favorites.total_height(theme);
        let narrow = self.layout.narrow_sidebar_rail;
        let radius = theme.resolve_radius(if narrow {
            theme.radii.tab
        } else {
            theme.radii.favorite
        });
        let border_w = theme.spacing.favorite_active_border_width;
        let high_contrast = theme.system.high_contrast;
        let mut animating = false;

        let tiles: Vec<AnyElement> = self
            .favorite_ids
            .iter()
            .enumerate()
            .filter_map(|(idx, &id)| {
                let tab = tabs_state.find(id)?;
                let is_active = active_tab == Some(id);
                let origin = self.favorites.cell_origin(idx, theme);
                let cell = div()
                    .absolute()
                    .left(px(origin.x))
                    .top(px(origin.y))
                    .w(px(cell_w.max(0.0)))
                    .h(px(cell_h.max(0.0)));
                if let Some(transfer) = self
                    .transfer
                    .as_ref()
                    .filter(|transfer| transfer.to == SlotKind::Essential && transfer.id == id)
                {
                    return Some(
                        cell.children(transfer.probe().map(transfer_motion::record))
                            .into_any_element(),
                    );
                }
                if let Some(probe) = self.favorites.tile_probe(id) {
                    return Some(
                        cell.child(
                            canvas(
                                move |bounds, window, _| {
                                    probe.set(Some(window.visual_bounds(bounds)));
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .into_any_element(),
                    );
                }
                if self.favorites.dragged() == Some(id)
                    || self.drag.shows_ghost()
                        && self.drag.source == Some(DragSource::Essential(id))
                {
                    return None;
                }
                let (dx, dy, tile_anim) = self.favorites.sample_offset(id, now);
                animating |= tile_anim;
                let bg = if is_active {
                    theme.palette.tab_active
                } else {
                    theme.palette.favorite
                };
                let hover_bg = if is_active {
                    theme.palette.favorite_selected_hover
                } else {
                    theme.palette.favorite_hover
                };
                let border_color = if is_active {
                    theme.palette.favorite_active_border
                } else {
                    Rgba {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }
                };
                let icon_opacity = if gray_sleeping
                    && tab.flags.has(TabFlag::Sleeping)
                    && !is_active
                    && !high_contrast
                {
                    SLEEPING_TAB_OPACITY
                } else {
                    1.0
                };
                let favicon = tab.favicon.and_then(|img_id| session.resolve_image(img_id));
                let drag_favicon = favicon.clone();
                let title = SharedString::from(Arc::clone(&tab.title));
                let drag_title = title.clone();
                let tile_bounds_cell: Rc<RefCell<Option<Bounds<Pixels>>>> =
                    Rc::new(RefCell::new(None));
                let tile_bounds_paint = Rc::clone(&tile_bounds_cell);
                let tile_bounds_hover = Rc::clone(&tile_bounds_cell);
                let tile_hover_entity = cx.entity().downgrade();
                let tile_hover_session = self.session.clone();
                let tile_probe = canvas(
                    move |bounds, window, _| {
                        *tile_bounds_paint.borrow_mut() = Some(window.visual_bounds(bounds));
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0();
                let marker = containers.marker(id, tab.space, hide_default);
                let container_color = (marker.a() > 0).then(|| core_color_to_rgba(marker));

                let tile = div()
                    .id(("essential", id.get()))
                    .role(Role::Tab)
                    .aria_label(title)
                    .aria_selected(is_active)
                    .size_full()
                    .rounded(radius)
                    .border(border_w)
                    .shadow(theme.control_shadows())
                    .child(
                        HoverFill::new(hover_bg, radius)
                            .base(bg)
                            .border(border_w, border_color),
                    )
                    .on_hover(move |hovered, _window, cx| {
                        if *hovered {
                            let dragging = tile_hover_entity
                                .read_with(cx, |this, _| this.drag.is_dragging())
                                .unwrap_or(false);
                            if dragging {
                                return;
                            }
                            let Some(bounds) = *tile_bounds_hover.borrow() else {
                                return;
                            };
                            if let Some(s) = tile_hover_session.upgrade() {
                                s.update(cx, |s, cx| {
                                    let anchor = s.surface_bounds_to_frame(true, bounds);
                                    s.schedule_tab_preview(id, anchor, true, cx);
                                });
                            }
                        } else if let Some(s) = tile_hover_session.upgrade() {
                            s.update(cx, |s, cx| s.note_tab_preview_exit(id, cx));
                        }
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            // Essentials activate on press (`favorites_grid.cpp:225`)
                            // and arm drag in case the pointer crosses threshold.
                            this.request(cx, move |browser, cx| browser.activate_tab(id, cx));
                            let (tile_origin, w, h) = tile_bounds_cell
                                .borrow()
                                .map_or((event.position, cell_w, cell_h), |b| {
                                    (b.origin, f32::from(b.size.width), f32::from(b.size.height))
                                });
                            this.arm_drag_press(
                                DragPressInfo {
                                    source: DragSource::Essential(id),
                                    pane: None,
                                    label: drag_title.clone(),
                                    favicon: drag_favicon.clone(),
                                    origin: event.position,
                                    grab: Point {
                                        x: f32::from(event.position.x - tile_origin.x),
                                        y: f32::from(event.position.y - tile_origin.y),
                                    },
                                    width: w,
                                    height: h,
                                },
                                cx,
                            );
                        }),
                    )
                    .on_aux_click(middle_only(cx.listener(
                        move |this, event: &gpui::ClickEvent, _, cx| {
                            this.with_session(cx, |session, cx| {
                                session.middle_click_tab(
                                    id,
                                    crate::session::commands::click_origin(event.modifiers()),
                                    cx,
                                );
                            });
                        },
                    )))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            if let Some(s) = this.session.upgrade() {
                                s.update(cx, |s, cx| {
                                    let anchor = s.surface_point_to_frame(true, event.position);
                                    let _ = s.request_menu(
                                        MenuKind::Tab,
                                        id.get(),
                                        anchor,
                                        event.modifiers.shift,
                                        cx,
                                    );
                                });
                            }
                        }),
                    )
                    .child(tile_probe)
                    .when_some(container_color, |el, color| {
                        el.child(kr_ui::ContainerMarker::new(
                            color,
                            gpui::Corners::all(radius),
                        ))
                    })
                    .child(div().opacity(icon_opacity).child(render_site_icon(
                        favicon,
                        if is_active {
                            theme.palette.icon
                        } else {
                            ink.icon
                        },
                        IconSurface::Chrome,
                        theme.spacing.icon_size,
                    )))
                    .children(TabAudio::from_flags(tab.flags).map(|audio| {
                        audio.badge(
                            id,
                            theme.palette.text,
                            cx.listener(move |this, _, _, cx| {
                                this.with_session(cx, |session, cx| {
                                    session.toggle_tab_mute(id, cx);
                                });
                            }),
                        )
                    }))
                    // The press already activated it for the pointer.
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        if event.is_keyboard() {
                            this.request(cx, move |browser, cx| browser.activate_tab(id, cx));
                        }
                    }));
                let tile = if stop == Some(id) {
                    FocusStop::new(tile, radius)
                        .inset()
                        .handle(self.list_keys.tile_handle().clone())
                        .into_any_element()
                } else {
                    tile.into_any_element()
                };
                let content = if dx.abs() > 0.0 || dy.abs() > 0.0 {
                    gpui::transformed(
                        tile,
                        gpui::SubtreeTransform {
                            offset: point(px(dx), px(dy)),
                            ..gpui::SubtreeTransform::default()
                        },
                    )
                    .into_any_element()
                } else {
                    tile
                };
                Some(cell.child(content).into_any_element())
            })
            .collect();

        if animating {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            });
        }

        let bounds_sink = Rc::clone(&self.favorites_bounds_cell);
        let grid_probe = canvas(
            move |bounds, _, _| {
                *bounds_sink.borrow_mut() = Some(bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let single = self.layout.toolbar_layout == ToolbarLayout::Single;
        let session_right = self.session.clone();
        Some(
            div()
                .flex_none()
                .w_full()
                .mb(px(4.0))
                .when(single, |el| {
                    el.pt(SINGLE_SIDEBAR.essentials_top)
                        .pb(SINGLE_SIDEBAR.essentials_bottom)
                })
                .child(
                    div()
                        .id("sidebar-essentials")
                        .role(Role::TabList)
                        .aria_label(t!("sidebar-essentials"))
                        .on_key_down(cx.listener(Self::on_tiles_key_down))
                        .relative()
                        .w_full()
                        .h(px(total_h))
                        .on_mouse_down(
                            MouseButton::Right,
                            move |event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(s) = session_right.upgrade() {
                                    let pos = event.position;
                                    let full = event.modifiers.shift;
                                    cx.defer(move |cx| {
                                        s.update(cx, |s, cx| {
                                            let anchor = s.surface_point_to_frame(true, pos);
                                            let _ = s.request_menu(
                                                MenuKind::Sidebar,
                                                SidebarZone::Essentials as u64,
                                                anchor,
                                                full,
                                                cx,
                                            );
                                        });
                                    });
                                }
                            },
                        )
                        .child(grid_probe)
                        .children(tiles),
                )
                .into_any_element(),
        )
    }

    /// The height of a list row without the gap below it.
    fn row_height(&self, theme: &Theme) -> Pixels {
        if self.layout.narrow_sidebar_rail && self.layout.sidebar_icon_only {
            px(sidebar_metrics::NARROW_RAIL_TILE)
        } else {
            theme.resolve_row_height(theme.spacing.tab_height)
        }
    }

    fn list_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(session_entity) = self.session.upgrade() else {
            return Vec::new();
        };
        self.drawn_rows = range.clone();
        let session = session_entity.read(cx);
        let store = session.store();
        let tabs_state = store.tabs();
        let folders = store.folders();
        let pages = store.multi_page();
        let containers = store.containers();
        let hide_default = store
            .settings()
            .appearance()
            .flags
            .has(AppearanceFlag::HideDefaultContainerMarkers);
        let gray_sleeping = gray_sleeping_tabs(store.settings().appearance().flags);

        let icon_only = self.layout.sidebar_icon_only;
        let narrow_rail = self.layout.narrow_sidebar_rail;
        let active = pages.presented_tab(tabs_state.active());
        let total_tabs = tabs_state.tabs().len();
        let highlighted_folder = self.drag.highlighted_folder();
        let recorder = Rc::clone(&self.drag.recorder);

        let theme = cx.theme();
        let row_height = self.row_height(theme);
        let slot_h = row_height + theme.spacing.tab_gap;
        let font_size = theme.scale_font(theme.typography.size);
        let font = Font {
            family: theme.typography.family.clone(),
            ..Font::default()
        };

        let stop = self.row_stop(session, window);
        // Titles clip at the row's title column and fade their tail instead of
        // showing an ellipsis; shaped lines are cached so re-renders never re-shape.
        let title_fade = &mut self.title_fade;
        let ink = session.control_ink(cx).0;
        let animate = theme.animations_enabled(cx);
        let mut out = Vec::with_capacity(range.len());
        let now = Instant::now();

        let ghost_row = self.drag.ghost_row();
        let split_look = |row: DisplayedRow| PreviewLook {
            height: row_height,
            indent: row
                .depth()
                .filter(|depth| *depth > 0 && !icon_only)
                .map_or(Pixels::ZERO, |depth| {
                    (px(folder_row_inset(depth)) - theme.spacing.tab_padding).max(Pixels::ZERO)
                }),
            icon_only,
            horizontal: false,
            fills: true,
            ink,
        };
        let row_focus =
            |key: DragSlotKey| (stop == Some(key)).then(|| self.list_keys.row_handle().clone());
        for slot_index in range {
            let Some(&row) = self.displayed_rows.get(slot_index) else {
                continue;
            };
            let guides = self
                .folder_guides
                .get(slot_index)
                .copied()
                .filter(|_| !icon_only)
                .unwrap_or_default();
            if ghost_row == Some(row.slot_key()) {
                // The decorative ghost represents this row during drag and
                // settlement. Preserve its layout slot without a second
                // paint, focus target, or hit region.
                out.push(
                    div()
                        .relative()
                        .h(slot_h)
                        .w_full()
                        .children(folder_guide_lines(guides, row_height, true, theme))
                        .into_any_element(),
                );
                continue;
            }
            if let Some(transfer) = self.transfer.as_ref().filter(|transfer| {
                transfer.to == SlotKind::Row && row.tab_id() == Some(transfer.id)
            }) {
                out.push(
                    div()
                        .relative()
                        .h(slot_h)
                        .pb(theme.spacing.tab_gap)
                        .child(
                            div()
                                .relative()
                                .h(row_height)
                                .w_full()
                                .children(transfer.probe().map(transfer_motion::record)),
                        )
                        .children(folder_guide_lines(guides, row_height, true, theme))
                        .into_any_element(),
                );
                continue;
            }
            if let Some(opening) = self.split.render(row, session, split_look(row), theme, now) {
                let pose = self.row_motion.sample(row.slot_key(), now);
                let opening = match pose {
                    Some(pose) => gpui::transformed(opening, pose).into_any_element(),
                    None => opening,
                };
                out.push(
                    div()
                        .relative()
                        .h(slot_h)
                        .pb(theme.spacing.tab_gap)
                        .child(opening)
                        .children(folder_guide_lines(guides, row_height, false, theme))
                        .into_any_element(),
                );
                continue;
            }
            let out_len = out.len();
            match row {
                DisplayedRow::Folder {
                    id,
                    depth,
                    collapsed,
                    ..
                } => {
                    let Some(folder) = folders.find(id) else {
                        continue;
                    };
                    let contains_active = self
                        .sections
                        .folder_rows()
                        .iter()
                        .find(|r| r.kind == FolderRowKind::Folder(id))
                        .is_some_and(|r| r.contains_active);
                    let name =
                        kr_core::presentation::menus::live_folder::live_folder_default_name(folder)
                            .map_or_else(
                                || SharedString::from(folder.name.clone()),
                                |key| kr_i18n::text(key.fluent_id()),
                            );
                    let live_status =
                        kr_core::presentation::menus::live_folder::present_live_folder_feedback(
                            folder,
                        );
                    let live_label = live_status.map(|status| {
                        t!(
                            "folders-live-folder-row-status",
                            folder = name.as_ref(),
                            status = status.text
                        )
                    });
                    let rename =
                        session.inline_rename(crate::session::rename::RenameTarget::Folder(id));
                    let drag_name = name.clone();
                    let inset = folder_row_inset(depth);
                    let highlighted = highlighted_folder == Some(id);
                    let bg = if highlighted {
                        if theme.system.high_contrast {
                            theme.palette.tab_active
                        } else {
                            theme.accent
                        }
                    } else {
                        Rgba {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }
                    };
                    let hover = theme.palette.tab_hover;
                    let provider = match folder.live_kind {
                        LiveFolderProvider::Off => LiveFolderProviderKind::None,
                        LiveFolderProvider::Rss => LiveFolderProviderKind::Rss,
                        LiveFolderProvider::PullRequests | LiveFolderProvider::Issues => {
                            LiveFolderProviderKind::GitHub
                        }
                    };
                    let artwork = FolderArtwork {
                        id,
                        name: name.clone(),
                        glyph: (!folder.glyph.is_empty())
                            .then(|| SharedString::from(folder.glyph.clone())),
                        provider,
                        open: !collapsed,
                        active: contains_active,
                        status: live_status
                            .filter(|_| !icon_only && !narrow_rail)
                            .map(|status| {
                                if status.warning {
                                    IconRole::Warning
                                } else {
                                    IconRole::Reload
                                }
                            }),
                        inset: px(inset),
                        guides,
                        icon_only,
                    };
                    if animate {
                        self.row_motion.exits.capture_folder(slot_index, &artwork);
                    }
                    let folder_icon = artwork.icon(animate);

                    let row_bounds: Rc<RefCell<Option<Bounds<Pixels>>>> =
                        Rc::new(RefCell::new(None));
                    let row_bounds_paint = Rc::clone(&row_bounds);
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, window, _| {
                            *row_bounds_paint.borrow_mut() = Some(window.visual_bounds(bounds));
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
                                DragSlotKey::Folder(id),
                                bounds,
                                false,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();
                    let row_bounds_down = Rc::clone(&row_bounds);
                    let row_bounds_right = Rc::clone(&row_bounds);
                    let icon_bounds = Rc::new(Cell::new(None));
                    let icon_bounds_right = Rc::clone(&icon_bounds);
                    let icon_probe = canvas(
                        move |bounds, window, _| {
                            icon_bounds.set(Some(window.visual_bounds(bounds)));
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();

                    let folder_row = artwork
                        .layout(row_height, theme)
                        .id(("folder", id.get()))
                        .role(Role::Button)
                        .aria_label(live_label.unwrap_or_else(|| name.clone()))
                        .bg(bg)
                        .when(!highlighted, |el| {
                            el.child(HoverFill::new(hover, theme.resolve_radius(theme.radii.tab)))
                        })
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                if let Some(s) = this.session.upgrade() {
                                    let row_bounds = *row_bounds_right.borrow();
                                    let icon_bounds = icon_bounds_right.get();
                                    let pos = event.position;
                                    s.update(cx, |s, cx| {
                                        let anchor = row_bounds.map_or_else(
                                            || s.surface_point_to_frame(true, pos),
                                            |b| s.surface_bounds_to_frame(true, b),
                                        );
                                        let icon_anchor = icon_bounds.map_or(anchor, |bounds| {
                                            s.surface_bounds_to_frame(true, bounds)
                                        });
                                        s.request_folder_menu(id, anchor, icon_anchor, cx);
                                    });
                                }
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                                if !this.layout.sidebar_icon_only {
                                    let (origin, w, h) = row_bounds_down.borrow().map_or(
                                        (event.position, 200.0, f32::from(row_height)),
                                        |b| {
                                            (
                                                b.origin,
                                                f32::from(b.size.width),
                                                f32::from(b.size.height),
                                            )
                                        },
                                    );
                                    this.arm_drag_press(
                                        DragPressInfo {
                                            source: DragSource::Folder(id),
                                            pane: None,
                                            label: drag_name.clone(),
                                            favicon: None,
                                            origin: event.position,
                                            grab: Point {
                                                x: f32::from(event.position.x - origin.x),
                                                y: f32::from(event.position.y - origin.y),
                                            },
                                            width: w,
                                            height: h,
                                        },
                                        cx,
                                    );
                                }
                            }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.drag.is_dragging() {
                                return;
                            }
                            let cmd = FolderCommand {
                                kind: FolderCommandKind::Collapse,
                                folder: Some(id),
                                collapsed: !collapsed,
                                ..FolderCommand::default()
                            };
                            crate::session::commands::request(
                                &this.session,
                                kr_core::command::UiCommand::Folders(cmd),
                                kr_core::command::CommandOrigin::User,
                                cx,
                            );
                        }))
                        .child(probe)
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .size(FOLDER.size)
                                .child(folder_icon)
                                .child(icon_probe),
                        )
                        .when(!icon_only, |el| {
                            el.child(
                                FolderArtwork::title(theme)
                                    .when(rename.is_none(), |title| title.child(name))
                                    .when_some(rename, ParentElement::child),
                            )
                        })
                        .when_some(
                            live_status.filter(|_| !icon_only && !narrow_rail),
                            |row, status| {
                                let label = SharedString::from(status.text.to_owned());
                                let session = self.session.clone();
                                row.child(
                                    div()
                                        .id(("live-folder-status", id.get()))
                                        .flex_none()
                                        .aria_label(label.clone())
                                        .on_hover(move |&hovered, window, cx| {
                                            let key = ("live-folder-status", id.get()).into();
                                            if hovered {
                                                if let Some(session) = session.upgrade() {
                                                    crate::chrome::tooltip::tooltip_hover(
                                                        key,
                                                        label.clone(),
                                                        Rc::clone(session.read(cx).host()),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            } else {
                                                crate::chrome::tooltip::tooltip_leave(&key, cx);
                                            }
                                        })
                                        .children(
                                            artwork.status.map(|role| {
                                                FolderArtwork::status_icon(role, theme)
                                            }),
                                        ),
                                )
                            },
                        );
                    let folder_row = match row_focus(DragSlotKey::Folder(id)) {
                        Some(focus) => {
                            FocusStop::new(folder_row, theme.resolve_radius(theme.radii.tab))
                                .inset()
                                .handle(focus)
                                .into_any_element()
                        }
                        None => folder_row.into_any_element(),
                    };
                    out.push(
                        div()
                            .id(("folder-slot", id.get()))
                            .relative()
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .child(folder_row)
                            .children(folder_guide_lines(guides, row_height, true, theme))
                            .into_any_element(),
                    );
                }
                DisplayedRow::Tab {
                    id,
                    depth,
                    split_panes,
                    ..
                } => {
                    let Some(tab) = tabs_state.find(id) else {
                        continue;
                    };
                    let split_group = pages.split_for_tab(id);
                    let is_active = if let Some(group) = split_group {
                        active.is_some_and(|a| group.tabs().contains(&a))
                    } else {
                        active == Some(id)
                    };
                    let title = SharedString::from(Arc::clone(&tab.title));
                    let drag_title = title.clone();
                    let favicon = tab.favicon.and_then(|img_id| session.resolve_image(img_id));
                    let inset = if depth > 0 {
                        folder_row_inset(depth)
                    } else {
                        0.0
                    };
                    let title_line = (!icon_only && !title.is_empty())
                        .then(|| title_fade.shape(&title, font_size, &font, window));
                    let marker = containers.marker(id, tab.space, hide_default);
                    let container_color = (marker.a() > 0).then(|| core_color_to_rgba(marker));

                    // An Essential has no room for words, and a tab away from its pin
                    // no longer shows the inbox.
                    let unread = (split_group.is_none()
                        && tab.flags.has(TabFlag::Pinned)
                        && !tab.flags.has(TabFlag::Favorite)
                        && !tab.flags.has(TabFlag::AwayFromPin))
                    .then(|| store.inbox().unread(id))
                    .flatten()
                    .map(|count| t!("inbox-unread", count = count));

                    let pane_views: Vec<SplitPaneView> = if split_group.is_some() {
                        split_panes
                            .into_iter()
                            .flatten()
                            .filter_map(|pane_id| {
                                let p_tab = tabs_state.find(pane_id)?;
                                let marker = containers.marker(pane_id, p_tab.space, hide_default);
                                Some(SplitPaneView {
                                    id: pane_id,
                                    title: SharedString::from(Arc::clone(&p_tab.title)),
                                    favicon: p_tab
                                        .favicon
                                        .and_then(|img_id| session.resolve_image(img_id)),
                                    active: active == Some(pane_id),
                                    container_color: (marker.a() > 0)
                                        .then(|| core_color_to_rgba(marker)),
                                    on_activate: Some(Box::new(cx.listener(
                                        move |this, _, _, cx| {
                                            if this.drag.is_dragging() {
                                                return;
                                            }
                                            this.request(cx, move |browser, cx| {
                                                browser.activate_tab(pane_id, cx);
                                            });
                                        },
                                    ))),
                                    session: self.session.clone(),
                                })
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };

                    let pane_favicons: Vec<(TabId, Option<Arc<gpui::RenderImage>>)> = pane_views
                        .iter()
                        .map(|pane| (pane.id, pane.favicon.clone()))
                        .collect();
                    let drag_favicon = favicon.clone();
                    let drag_entity = cx.entity().downgrade();
                    let row_hover_entity = drag_entity.clone();
                    let row_hover_session = self.session.clone();
                    let row_elem = TabRow::new(id, slot_index, title, title_line)
                        .chrome_ink(ink)
                        .rename(
                            session.inline_rename(crate::session::rename::RenameTarget::Tab(id)),
                        )
                        .favicon(favicon)
                        .active(is_active)
                        .sleeping(gray_sleeping && tab.flags.has(TabFlag::Sleeping))
                        .crashed(tab.flags.has(TabFlag::Crashed))
                        .attention(tab.flags.has(TabFlag::Attention))
                        .icon_only(icon_only, narrow_rail)
                        .depth_inset(inset)
                        .folder_guides(guides)
                        .container_color(container_color)
                        .detail(unread)
                        .position(slot_index + 1, total_tabs.max(1))
                        .split_panes(pane_views);
                    if animate {
                        self.row_motion.exits.capture_tab(id, slot_index, &row_elem);
                    }
                    let row_elem = row_elem
                        .focus(row_focus(DragSlotKey::Tab(id)))
                        .recorder(Rc::clone(&recorder))
                        .on_hover(move |hovered, bounds, _window, cx| {
                            if hovered {
                                let dragging = row_hover_entity
                                    .read_with(cx, |this, _| this.drag.is_dragging())
                                    .unwrap_or(false);
                                if dragging {
                                    return;
                                }
                                let Some(bounds) = bounds else {
                                    return;
                                };
                                if let Some(s) = row_hover_session.upgrade() {
                                    s.update(cx, |s, cx| {
                                        let anchor = s.surface_bounds_to_frame(true, bounds);
                                        s.schedule_tab_preview(id, anchor, true, cx);
                                    });
                                }
                            } else if let Some(s) = row_hover_session.upgrade() {
                                s.update(cx, |s, cx| s.note_tab_preview_exit(id, cx));
                            }
                        })
                        .on_activate(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            if this.drag.is_dragging() {
                                return;
                            }
                            if event.click_count() == 2 {
                                this.request(cx, move |browser, cx| {
                                    browser.request_tab_rename(id, cx);
                                });
                                return;
                            }
                            crate::session::commands::request(
                                &this.session,
                                kr_core::command::UiCommand::Tabs(
                                    kr_core::command::tabs::TabAction::Activate(id),
                                ),
                                crate::session::commands::click_origin(event.modifiers()),
                                cx,
                            );
                        }))
                        .on_close(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            crate::session::commands::request(
                                &this.session,
                                kr_core::command::UiCommand::Tabs(
                                    kr_core::command::tabs::TabAction::Close(id),
                                ),
                                crate::session::commands::click_origin(event.modifiers()),
                                cx,
                            );
                        }))
                        .on_middle_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, _, cx| {
                                this.with_session(cx, |session, cx| {
                                    session.middle_click_tab(
                                        id,
                                        crate::session::commands::click_origin(event.modifiers()),
                                        cx,
                                    );
                                });
                            },
                        ))
                        .audio(
                            TabAudio::from_flags(tab.flags),
                            cx.listener(move |this, _, _, cx| {
                                this.with_session(cx, |session, cx| {
                                    session.toggle_tab_mute(id, cx);
                                });
                            }),
                        )
                        .on_reset(session.can_reset_pinned_tab(id).then(|| {
                            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                                this.with_session(cx, |session, cx| {
                                    session.reset_pinned_tab(id, cx);
                                });
                            })
                        }))
                        .on_context_menu(cx.listener(
                            move |this, event: &gpui::MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                if let Some(s) = this.session.upgrade() {
                                    s.update(cx, |s, cx| {
                                        let anchor = s.surface_point_to_frame(true, event.position);
                                        let _ = s.request_menu(
                                            MenuKind::Tab,
                                            id.get(),
                                            anchor,
                                            event.modifiers.shift,
                                            cx,
                                        );
                                    });
                                }
                            },
                        ))
                        .on_drag_press(move |pane_opt, pos, origin, w, h, _window, cx| {
                            let label = drag_title.clone();
                            let drag_icon = pane_opt
                                .and_then(|pid| {
                                    pane_favicons
                                        .iter()
                                        .find(|(id, _)| *id == pid)
                                        .and_then(|(_, img)| img.clone())
                                })
                                .or_else(|| drag_favicon.clone());
                            drop(drag_entity.update(cx, |this, cx| {
                                this.arm_drag_press(
                                    DragPressInfo {
                                        source: DragSource::Tab(id),
                                        pane: pane_opt,
                                        label,
                                        favicon: drag_icon,
                                        origin: pos,
                                        grab: Point {
                                            x: f32::from(pos.x - origin.x),
                                            y: f32::from(pos.y - origin.y),
                                        },
                                        width: w,
                                        height: h,
                                    },
                                    cx,
                                );
                            }));
                        });
                    out.push(row_elem.into_any_element());
                }
                DisplayedRow::PinnedHeader => {
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
                                DragSlotKey::PinnedHeader,
                                bounds,
                                false,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();
                    out.push(
                        div()
                            .id("sidebar-pinned-header")
                            .relative()
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .flex()
                            .items_center()
                            .px(theme.spacing.tab_padding)
                            .child(probe)
                            .child(pinned_heading(icon_only, theme))
                            .into_any_element(),
                    );
                }
                DisplayedRow::TodayHeader => {
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
                                DragSlotKey::TodayHeader,
                                bounds,
                                false,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();
                    out.push(
                        div()
                            .id("sidebar-today-header")
                            .relative()
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .child(probe)
                            .child(ClearTabsRow::placed(self.clear_tabs.clone()))
                            .into_any_element(),
                    );
                }
                DisplayedRow::NewTabRow => {
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
                                DragSlotKey::NewTabRow,
                                bounds,
                                false,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();
                    let hover = theme.palette.tab_hover;
                    let radius = theme.resolve_radius(theme.radii.tab);
                    let new_tab_row = new_tab_layout(row_height, icon_only, theme)
                        .id("sidebar-new-tab")
                        .role(Role::Button)
                        .aria_label(t!("sidebar-new-tab"))
                        .child(host_anchor_probe(
                            Rc::clone(&self.caption_controls),
                            true,
                            AnchorTarget::Element(Element::NewTab),
                        ))
                        .rounded(radius)
                        .child(HoverFill::new(hover, radius))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.with_session(cx, |session, cx| {
                                    let anchor =
                                        session.surface_point_to_frame(true, event.position);
                                    let _ = session.request_menu(
                                        MenuKind::NewTabContainers,
                                        0,
                                        anchor,
                                        false,
                                        cx,
                                    );
                                });
                            }),
                        )
                        // The "New tab opens" setting decides
                        // (`shell.cpp:522-546`).
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(session) = this.session.upgrade() {
                                cx.defer(move |cx| {
                                    session.update(cx, ShellSession::open_launcher);
                                });
                            }
                        }))
                        .child(new_tab_icon(theme))
                        .when(!icon_only, |el| {
                            el.child(new_tab_label(theme))
                                .child(Self::render_tab_menu_button(&self.tab_menu_bounds, cx))
                        });
                    out.push(
                        div()
                            .id("sidebar-new-tab-slot")
                            .relative()
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .child(probe)
                            .child(FocusStop::new(new_tab_row, radius).inset())
                            .into_any_element(),
                    );
                }
            }
            if out.len() > out_len
                && let Some(pose) = self.row_motion.sample(row.slot_key(), now)
                && let Some(row_element) = out.pop()
            {
                out.push(gpui::transformed(row_element, pose).into_any_element());
            }
        }

        out
    }

    /// The New Tab row's trailing button. It sits in the tabs' close column.
    fn render_tab_menu_button(
        measured: &Rc<Cell<Bounds<Pixels>>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let measured = Rc::clone(measured);
        div()
            .flex_none()
            .relative()
            .size(theme.spacing.close_button_size)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    move |bounds, window, _| measured.set(window.visual_bounds(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                IconButton::new(
                    "sidebar-tab-menu",
                    Icon::Role(IconRole::ChevronDown),
                    t!("tabs-menu"),
                )
                .tab_stop()
                .size(theme.spacing.close_button_size)
                .icon_size(ICON_PACKS.tab_close_size)
                .color(theme.chrome_ink.muted)
                .on_click(cx.listener(|this, _, _, cx| {
                    // The row underneath opens a tab.
                    cx.stop_propagation();
                    let bounds = this.tab_menu_bounds.get();
                    if let Some(session) = this.session.upgrade() {
                        cx.defer(move |cx| {
                            session.update(cx, |session, cx| {
                                let anchor = session.surface_bounds_to_frame(true, bounds);
                                session.request_new_tab_menu(anchor, cx);
                            });
                        });
                    }
                })),
            )
            .into_any_element()
    }

    fn render_workspace_row(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let ink = self.control_ink(cx).0;
        let session_entity = self.session.upgrade();
        let session_ref = session_entity.as_ref().map(|s| s.read(cx));
        let incognito = session_ref.is_some_and(|s| s.store().window().theme.incognito);
        let spaces = session_ref.map_or(&[][..], |s| s.store().workspaces().spaces());
        let active_space_id = session_ref.and_then(|s| s.store().workspaces().active());
        let icons = self.layout.sidebar_icon_only;
        let narrow = self.layout.narrow_sidebar_rail;
        let active_space = active_space_id
            .and_then(|id| spaces.iter().find(|s| s.id == Some(id)))
            .or_else(|| spaces.first());

        let name: SharedString = active_space.map_or_else(
            || t!("workspace-workspace"),
            |s| SharedString::from(s.name.clone()),
        );
        let active_id = active_space.and_then(|s| s.id);
        let icon_tint = active_space
            .filter(|s| !theme.system.high_contrast && s.color.a() > 0)
            .map_or(ink.icon, |s| core_color_to_rgba(s.color));

        let glyph_str = if narrow && !incognito {
            NARROW_RAIL_SPACE_GLYPH
        } else {
            active_space.map_or("", |s| s.glyph.as_str())
        };
        let lead: AnyElement = if !incognito && !glyph_str.is_empty() {
            let family = glyph_font_family(glyph_str, theme);
            div()
                .flex_none()
                .w(theme.spacing.icon_size)
                .h(theme.spacing.icon_size)
                .flex()
                .items_center()
                .justify_center()
                .font_family(family)
                .text_size(theme.spacing.icon_size)
                .text_color(icon_tint)
                .child(SharedString::from(glyph_str.to_owned()))
                .into_any_element()
        } else {
            let role = if incognito {
                IconRole::Incognito
            } else {
                IconRole::Home
            };
            IconView::new(Icon::Role(role))
                .size(theme.spacing.icon_size)
                .color(icon_tint)
                .surface(IconSurface::Chrome)
                .into_any_element()
        };

        let height: Pixels = if narrow && icons {
            px(sidebar_metrics::NARROW_RAIL_TILE)
        } else if icons {
            theme.spacing.workspace_collapsed_height
        } else {
            theme.spacing.workspace_height
        };
        let hover = theme.palette.tab_hover;
        let radius = theme.resolve_radius(theme.radii.tab);

        let active_target = active_id.map_or(0, SpaceId::get);
        let row = div()
            .id("sidebar-workspace")
            .role(Role::Button)
            .aria_label(name.clone())
            .relative()
            .flex_none()
            .h(height)
            .w_full()
            .flex()
            .items_center()
            .when(icons, Styled::justify_center)
            .when(!icons, |el| {
                el.gap(theme.spacing.workspace_gap)
                    .pl(theme.spacing.tab_padding + theme.spacing.workspace_inset)
                    .pr(theme.spacing.tab_padding)
            })
            .rounded(radius)
            .child(HoverFill::new(hover, radius))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if let Some(s) = this.session.upgrade() {
                    let full = event.modifiers().shift;
                    cx.defer(move |cx| {
                        s.update(cx, |s, cx| {
                            let anchor = s.element_anchor(Element::Workspace);
                            let _ = s.request_menu(
                                MenuKind::Workspaces,
                                active_target,
                                anchor,
                                full,
                                cx,
                            );
                        });
                    });
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(s) = this.session.upgrade() {
                        let full = event.modifiers.shift;
                        cx.defer(move |cx| {
                            s.update(cx, |s, cx| {
                                let anchor = s.element_anchor(Element::Workspace);
                                let _ = s.request_menu(
                                    MenuKind::Space,
                                    active_target,
                                    anchor,
                                    full,
                                    cx,
                                );
                            });
                        });
                    }
                }),
            )
            .child(workspace_anchor_probe(Rc::clone(&self.caption_controls)))
            .child(lead)
            .when(!icons, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_family(theme.typography.family.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(theme.scale_font(theme.typography.size_workspace))
                        .text_color(ink.muted)
                        .child(name),
                )
                .child(
                    IconView::new(Icon::Role(IconRole::ChevronDown))
                        .size(theme.spacing.icon_size)
                        .color(ink.muted)
                        .surface(IconSurface::Chrome),
                )
            });
        FocusStop::new(row, radius).into_any_element()
    }

    fn control_ink(&self, cx: &App) -> (kr_ui::ChromeInk, bool) {
        self.session.upgrade().map_or_else(
            || (cx.theme().chrome_ink, false),
            |session| session.read(cx).control_ink(cx),
        )
    }

    fn render_footer(&self, creating_space: bool, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let ink = self.control_ink(cx).0;
        let icons = self.layout.sidebar_icon_only;
        let hover = theme.palette.tab_hover;
        let button_radius = theme.resolve_radius(theme.radii.button);

        let session = self.session.upgrade();
        let library_chrome = session.as_ref().map(|session| {
            crate::downloads::library_button_chrome(
                session.read(cx),
                self.library_sprite.clone(),
                true,
                cx,
            )
        });
        let sprite_hover = cx.listener(Self::on_library_hover);
        let library_button = div()
            .id("sidebar-library")
            .role(Role::Button)
            .aria_label(t!("library-library"))
            .relative()
            .flex_none()
            .size(theme.spacing.button_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(button_radius)
            .child(HoverFill::button(hover, button_radius))
            .on_click(cx.listener(|this, _, _, cx| {
                this.request(cx, Browser::toggle_library);
            }))
            .child(host_anchor_probe(
                Rc::clone(&self.caption_controls),
                true,
                AnchorTarget::Element(Element::Library),
            ))
            .map(|el| match library_chrome {
                Some((visual, hover)) => el.child(visual).on_hover(move |event, window, cx| {
                    sprite_hover(event, window, cx);
                    hover(event, window, cx);
                }),
                None => el
                    .child(SpriteIcon::placed(
                        self.library_sprite.clone(),
                        LIBRARY.button_sprite_tile,
                    ))
                    .on_hover(sprite_hover),
            });
        let library_button = FocusStop::new(library_button, button_radius);
        let shelf = session.map(|session| session.read(cx).download_shelf());

        let create_button = div()
            .relative()
            .flex_none()
            .size(theme.spacing.button_size)
            .child(create_anchor_probe(Rc::clone(&self.caption_controls)))
            .child(
                IconButton::new(
                    "sidebar-create",
                    Icon::Role(IconRole::Add),
                    t!("sidebar-create"),
                )
                .tab_stop()
                .size(theme.spacing.button_size)
                .icon_size(theme.spacing.icon_size)
                .color(ink.icon)
                .surface(IconSurface::Chrome)
                .enabled(!creating_space)
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                    if let Some(s) = this.session.upgrade() {
                        let full = event.modifiers().shift;
                        cx.defer(move |cx| {
                            s.update(cx, |s, cx| {
                                let anchor = s.element_anchor(Element::Create);
                                let _ = s.request_menu(MenuKind::Create, 0, anchor, full, cx);
                            });
                        });
                    }
                })),
            );

        if icons {
            return div()
                .relative()
                .flex_none()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(theme.spacing.tab_gap)
                .pb(theme.spacing.sidebar_padding)
                .child(library_button)
                .child(create_button)
                .when(!creating_space, |el| {
                    el.children(shelf.map(|shelf| {
                        div()
                            .absolute()
                            .bottom(theme.spacing.button_size * 2.0)
                            .w_full()
                            .child(shelf)
                    }))
                })
                .into_any_element();
        }

        div()
            .relative()
            .flex_none()
            .h(theme.spacing.toolbar_height)
            .w_full()
            .flex()
            .items_center()
            .child(library_button)
            .child(SpaceStrip::placed(self.space_strip.clone()))
            .child(create_button)
            .when(!creating_space, |el| {
                el.children(shelf.map(|shelf| {
                    div()
                        .absolute()
                        .bottom(theme.spacing.toolbar_height)
                        .w_full()
                        .child(shelf)
                }))
            })
            .into_any_element()
    }

    /// Renders the complete vertical sidebar, optionally mounting the
    /// single-sidebar (`ToolbarLayout::Single`) header rows above the workspace
    /// switcher (`sidebar_chrome.cpp:106-108`).
    fn sync_transfer_frame(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(transfer) = self.transfer.as_mut() else {
            return;
        };
        let theme = cx.theme();
        if !theme.animations_enabled(cx)
            || transfer.expired(
                Instant::now(),
                window,
                theme.duration(kr_ui::tokens::motion::SIDEBAR_PIN_MS),
            )
        {
            self.transfer = None;
        } else if let Some(probe) = transfer.queue(window) {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |this, cx| {
                    let Some(transfer) = this
                        .transfer
                        .as_mut()
                        .filter(|transfer| transfer.owns(&probe))
                    else {
                        return;
                    };
                    if !transfer.measured(&probe) {
                        this.transfer = None;
                    }
                    cx.notify();
                }));
            });
        } else {
            window.request_animation_frame();
        }
    }

    fn render_transfer(&mut self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let transfer = self.transfer.as_ref()?;
        let id = transfer.id;
        let to = transfer.to;
        let origin = self.drag.recorder.borrow().surface_bounds?.origin;
        let session = self.session.upgrade()?;
        let model = session.read(cx);
        let tab = model.store().tabs().find(id)?;
        let theme = cx.theme();
        let title = SharedString::from(tab.title.clone());
        let font = Font {
            family: theme.typography.family.clone(),
            ..Font::default()
        };
        let line = self.title_fade.shape(
            &title,
            theme.scale_font(theme.typography.size),
            &font,
            window,
        );
        let pose = transfer.sample(Instant::now(), theme);
        let favicon = tab.favicon.and_then(|image| model.resolve_image(image));
        let drag_favicon = favicon.clone();
        let drag_title = title.clone();
        let artwork = transfer_motion::Artwork {
            title,
            line,
            favicon,
            active: model
                .store()
                .multi_page()
                .presented_tab(model.store().tabs().active())
                == Some(id),
        };
        Some(
            transfer_motion::render(id, pose, origin, artwork, theme)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        let origin = pose.bounds.origin;
                        this.arm_drag_press(
                            DragPressInfo {
                                source: match to {
                                    SlotKind::Row => DragSource::Tab(id),
                                    SlotKind::Essential => DragSource::Essential(id),
                                },
                                pane: None,
                                label: drag_title.clone(),
                                favicon: drag_favicon.clone(),
                                origin: event.position,
                                grab: Point {
                                    x: f32::from(event.position.x - origin.x),
                                    y: f32::from(event.position.y - origin.y),
                                },
                                width: f32::from(pose.bounds.size.width),
                                height: f32::from(pose.bounds.size.height),
                            },
                            cx,
                        );
                    }),
                )
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    if !this.drag.is_dragging() {
                        let rename = to == SlotKind::Row && event.click_count() == 2;
                        this.request(cx, move |browser, cx| {
                            if rename {
                                browser.request_tab_rename(id, cx);
                            } else {
                                browser.activate_tab(id, cx);
                            }
                        });
                    }
                }))
                .on_aux_click(middle_only(cx.listener(
                    move |this, event: &gpui::ClickEvent, _, cx| {
                        this.with_session(cx, |session, cx| {
                            session.middle_click_tab(
                                id,
                                crate::session::commands::click_origin(event.modifiers()),
                                cx,
                            );
                        });
                    },
                )))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let Some(session) = this.session.upgrade() else {
                            return;
                        };
                        let full = event.modifiers.shift;
                        cx.defer(move |cx| {
                            session.update(cx, |session, cx| {
                                let anchor = session.surface_bounds_to_frame(true, pose.bounds);
                                let _ =
                                    session.request_menu(MenuKind::Tab, id.get(), anchor, full, cx);
                            });
                        });
                    }),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_with_header(
        &mut self,
        single_header: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let window_id = window.window_handle().window_id();
        if self
            .activation_subscription
            .as_ref()
            .is_none_or(|(id, _)| *id != window_id)
        {
            let sub = cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    if this.drag.is_active() {
                        this.cancel_drag(cx);
                    }
                    this.space_strip.update(cx, SpaceStrip::cancel);
                }
            });
            self.activation_subscription = Some((window_id, sub));
        }

        self.sync_library_sprite_colors(window, cx);
        self.settle_drag_in_space(window, cx);

        let now = Instant::now();
        let (swipe_offset, swipe_animating) = self.swipe.sample_offset(now);
        let (add_progress, add_animating) = self.swipe.sample_add(now);
        let swipe_offset = add_progress.map_or(swipe_offset, |progress| {
            progress * kr_core::metrics::workspace_swipe::ADD_STRIP_TRANSLATION
        });
        if swipe_animating || add_animating {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            });
        }

        self.sync_transfer_frame(window, cx);
        let transfer = self.render_transfer(window, cx);
        let essentials = self.render_favorites_grid(window, cx);
        let theme = cx.theme();
        let pad = if self.layout.sidebar_icon_only {
            px(sidebar_metrics::COLLAPSED_PADDING)
        } else {
            theme.spacing.sidebar_padding
        };
        let count = self.displayed_rows.len();
        let show_single_header = self.layout.toolbar_layout == ToolbarLayout::Single;

        let surface_recorder = Rc::clone(&self.drag.recorder);
        let sidebar_caption = Rc::clone(&self.caption_controls);
        let sidebar_session = self.session.clone();
        let drag_active = self.drag.is_active();
        let drag_weak = cx.entity().downgrade();
        let move_weak = drag_weak.clone();
        let up_weak = drag_weak;
        let surface_probe = canvas(
            move |bounds, window, cx| {
                surface_recorder.borrow_mut().surface_bounds = Some(bounds);
                {
                    let mut guard = sidebar_caption.borrow_mut();
                    guard.begin_sidebar_pass(window.window_handle().window_id(), bounds.origin);
                    guard.queue_reveal_root_if_needed(window, cx);
                }
                schedule_caption_publish(&sidebar_caption, &sidebar_session, window);
            },
            move |_, (), window, _| {
                if !drag_active {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        drop(move_weak.update(cx, |this, cx| {
                            this.on_drag_mouse_move(event, window, cx);
                        }));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        drop(up_weak.update(cx, |this, cx| {
                            this.on_drag_mouse_up(event, window, cx);
                        }));
                    }
                });
            },
        )
        .absolute()
        .inset_0();

        let (downloads_clip, clip_animating) = self
            .session
            .upgrade()
            .map_or((Pixels::ZERO, false), |session| {
                session.read(cx).download_shelf().read(cx).sidebar_clip(cx)
            });
        self.downloads_clip = downloads_clip;
        if clip_animating {
            window.request_animation_frame();
        }
        let list_recorder = Rc::clone(&self.drag.recorder);
        let list_probe = canvas(
            move |bounds, window, _| {
                list_recorder.borrow_mut().list_bounds =
                    Some(bounds.intersect(&window.content_mask().bounds));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        self.drag
            .tick_ghost_return(theme.animations_enabled(cx), window, cx, |this| {
                &mut this.drag
            });
        if !theme.animations_enabled(cx) {
            self.row_motion.stop();
            self.space_slide.stop();
            self.favorites.finish_without_tile(theme, false);
            self.drag.release_drop_ghost();
        }
        let now = Instant::now();
        let scroll = self.list_scroll.0.borrow().base_handle.clone();
        if self
            .row_motion
            .advance(now, theme, &scroll, window.scale_factor())
        {
            window.request_animation_frame();
        }
        if self.split.advance(now) | self.drag.is_reshaping(now, theme) {
            window.request_animation_frame();
        }
        let space_slide = self.space_slide.step(now);
        if space_slide.is_some() {
            window.request_animation_frame();
        }

        let drag_overlay = if self.drag.shows_ghost() {
            let mut recorder = self.drag.recorder.borrow_mut();
            let origin = recorder
                .surface_bounds
                .map_or_else(GpuiPoint::default, |b| b.origin);
            let scroll = self.list_scroll.0.borrow().base_handle.clone();
            let slots = recorder.measured_slots(&self.displayed_rows, Some(&scroll));
            let rtl = self
                .session
                .upgrade()
                .is_some_and(|s| s.read(cx).store().window().right_to_left);
            let tile_size = self.favorites.cell_size(theme);
            render_drag_overlay(&self.drag, slots, origin, tile_size, rtl, theme)
        } else {
            None
        };

        let creating_space =
            self.layout.sidebar_creating_space || self.space_creation.read(cx).owns_input(cx);

        let mut root = div()
            .id("sidebar-chrome-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .px(pad)
            .on_hover(cx.listener(|this, &hovered, _, cx| {
                this.clear_tabs
                    .update(cx, |row, cx| row.sidebar_hover(hovered, cx));
            }))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    if let Some(s) = this.session.upgrade() {
                        s.update(cx, |s, cx| {
                            let anchor = s.surface_point_to_frame(true, event.position);
                            let _ = s.request_menu(
                                MenuKind::Sidebar,
                                SidebarZone::Frame as u64,
                                anchor,
                                event.modifiers.shift,
                                cx,
                            );
                        });
                    }
                }),
            )
            .child(surface_probe)
            .when(show_single_header, |el| el.children(single_header));

        if creating_space {
            root = root
                .child(
                    div()
                        .id("space-creation-scroll")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(self.space_creation.clone()),
                )
                .child(self.render_footer(true, cx));
            return root.into_any_element();
        }

        let session = self.session.upgrade();
        let plugin_slot = |id, side| {
            session
                .as_ref()
                .and_then(|session| session.read(cx).plugin_slot(id, side, cx))
        };
        use crate::plugins::slots::SlotSide::{After, Before};
        use kr_core::plugin::slots::SlotId::{SidebarFooter, SidebarHeader};
        root.children(plugin_slot(SidebarHeader, Before))
            .child(self.render_workspace_row(cx))
            .children(plugin_slot(SidebarHeader, After))
            .children(essentials)
            .when(
                (!self.sections.favorites().is_empty() || !self.sections.today().is_empty())
                    && self.sections.pinned().is_empty()
                    && self.sections.folder_rows().is_empty(),
                |root| {
                    let tokens = &kr_ui::tokens::chrome::CLEAR_TABS;
                    let height = if self.layout.sidebar_icon_only {
                        theme.spacing.separator_thickness
                    } else {
                        (theme.scale_font(tokens.font_size)
                            * kr_ui::tokens::menus::MENU_LINE_HEIGHT)
                            .round()
                            .max(tokens.icon_size)
                    };
                    root.child(
                        div()
                            .h(height)
                            .flex_none()
                            .child(ClearTabsRow::placed(self.clear_tabs.clone())),
                    )
                },
            )
            .child({
                let rows = div()
                    .relative()
                    .left(px(swipe_offset))
                    .size_full()
                    .children(self.row_motion.exits.render(scroll.bounds(), now, theme))
                    .children(self.space_slide.leaving(scroll.bounds(), theme))
                    .child(
                        uniform_list(
                            "sidebar-tabs",
                            count,
                            cx.processor(|this, range: Range<usize>, window, cx| {
                                this.list_rows(range, window, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .fixed_item_height(self.row_height(theme) + theme.spacing.tab_gap)
                        .size_full()
                        .map(|mut list| {
                            // A sideways swipe is not the list's to scroll.
                            list.style().restrict_scroll_to_axis = Some(true);
                            list
                        }),
                    );
                let tabs = div()
                    .id("sidebar-tab-list")
                    .role(Role::TabList)
                    .aria_label(t!("sidebar-tabs"))
                    .on_key_down(cx.listener(Self::on_list_key_down))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            if let Some(s) = this.session.upgrade() {
                                s.update(cx, |s, cx| {
                                    let anchor = s.surface_point_to_frame(true, event.position);
                                    let _ = s.request_menu(
                                        MenuKind::Sidebar,
                                        SidebarZone::Tabs as u64,
                                        anchor,
                                        event.modifiers.shift,
                                        cx,
                                    );
                                });
                            }
                        }),
                    )
                    .children(add_progress.map(|progress| super::swipe_add::badge(progress, theme)))
                    .child(list_probe)
                    .child(match space_slide {
                        Some(x) => gpui::transformed(
                            rows,
                            gpui::SubtreeTransform {
                                offset: point(x, Pixels::ZERO),
                                ..gpui::SubtreeTransform::default()
                            },
                        )
                        .into_any_element(),
                        None => rows.into_any_element(),
                    });
                if downloads_clip > Pixels::ZERO {
                    gpui::transformed(
                        tabs,
                        gpui::SubtreeTransform {
                            clip_insets: Some(Edges {
                                bottom: downloads_clip,
                                ..Edges::default()
                            }),
                            ..gpui::SubtreeTransform::default()
                        },
                    )
                    .into_any_element()
                } else {
                    tabs.into_any_element()
                }
            })
            .children(
                self.session
                    .upgrade()
                    .map(|session| crate::media::sidebar_stack(session.read(cx))),
            )
            .children(plugin_slot(SidebarFooter, Before))
            .child(self.render_footer(false, cx))
            .children(plugin_slot(SidebarFooter, After))
            .children(session.as_ref().and_then(|session| {
                crate::plugins::mount::recovery(session.read(cx), &self.session, cx)
            }))
            .children(transfer)
            .children(drag_overlay)
            .into_any_element()
    }
}

impl Render for SidebarChrome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.control_ink(cx).1 {
            window.request_animation_frame();
        }
        let single_header = (self.layout.toolbar_layout == ToolbarLayout::Single).then(|| {
            let nav = self
                .session
                .upgrade()
                .map_or_default(|s| s.read(cx).nav_state().clone());
            let hiding = self.layout.sidebar_creating_space;
            let theme = cx.theme();
            let (opacity, animating) = self.creation_address_fade.sample(
                hiding,
                theme.animations_enabled(cx),
                theme,
                Instant::now(),
            );
            if animating {
                window.request_animation_frame();
            }
            render_single_sidebar_header(
                &self.browser,
                &self.session,
                &self.layout,
                &nav,
                &mut self.address_fade,
                &self.caption_controls,
                opacity,
                window,
                cx,
            )
        });
        self.render_with_header(single_header, window, cx)
    }
}

#[derive(Clone, Copy, Debug)]
enum FolderDropIntent {
    MoveTab {
        tab: TabId,
        folder: FolderId,
        child_index: Option<usize>,
    },
    Reorder {
        folder: FolderId,
        parent: Option<FolderId>,
        index: usize,
        child_index: Option<usize>,
    },
}

impl FolderDropIntent {
    const fn destination(self) -> Destination {
        match self {
            Self::MoveTab {
                tab,
                folder,
                child_index,
            } => Destination::FolderTab {
                tab,
                folder,
                child_index,
            },
            Self::Reorder {
                folder,
                parent,
                index,
                child_index,
            } => Destination::Folder {
                folder,
                parent,
                order: index,
                child_index,
            },
        }
    }
}

fn dispatch_drop_intent(
    session: &mut ShellSession,
    folder_drop: Option<FolderDropIntent>,
    move_tab: bool,
    dragged_tab: Option<TabId>,
    neighbours: (Option<TabId>, Option<TabId>),
    section: TabDropSection,
    cx: &mut Context<ShellSession>,
) {
    if let Some(intent) = folder_drop {
        match intent {
            FolderDropIntent::MoveTab {
                tab,
                folder,
                child_index,
            } => {
                session.drop_tab_to_folder_at(tab, folder, child_index, cx);
            }
            FolderDropIntent::Reorder {
                folder,
                parent,
                index,
                child_index,
            } => session.drop_folder_reorder(folder, parent, index, child_index, cx),
        }
    } else if move_tab && let Some(tab) = dragged_tab {
        session.drop_tab(
            TabDrop {
                tab,
                previous: neighbours.0,
                next: neighbours.1,
                section,
                displayed_space: None,
            },
            cx,
        );
    }
}

fn split_panes_array(
    pages: &kr_core::state::multi_page_state::MultiPageState,
    tab_id: TabId,
) -> [Option<TabId>; MAX_SPLIT_MEMBERS] {
    let mut panes = [None; MAX_SPLIT_MEMBERS];
    if let Some(group) = pages.split_for_tab(tab_id) {
        for (slot, &member) in panes.iter_mut().zip(group.tabs().iter()) {
            *slot = Some(member);
        }
    }
    panes
}

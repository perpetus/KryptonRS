//! Vertical sidebar chrome: workspace header, Essentials grid, virtualized
//! folders + pinned + Today tab list with drag/drop, Library sprite button,
//! workspace swipe gesture, footer Space strip with horizontal scroll, and
//! Create trigger (ported from `sidebar_chrome.cpp:87-563`, `tab_list_drag.cpp`,
//! `favorites_grid.cpp`, and `workspace_gesture.cpp`).

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, Font, FontWeight, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point as GpuiPoint, Render, Rgba, Role,
    ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Subscription, UniformListScrollHandle,
    WeakEntity, Window, WindowId, canvas, div, point, px, uniform_list,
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
        layout::{LayoutFlag, ToolbarLayout},
        menu::{MenuKind, SidebarZone},
        multi_page::split::MAX_SPLIT_MEMBERS,
        tab_drop::TabDropSection,
        tabs::TabFlag,
        window::{Element, WindowFlag},
    },
    presentation::{
        folders::{FolderRowKind, folder_row_inset},
        tabs::{TabSections, gray_sleeping_tabs},
    },
    state::store::drag::TabDrop,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, EllipsisCache, FolderIcon, Icon, IconButton, IconRole,
    IconSurface, IconView, LiveFolderProviderKind, Sprite, SpriteIcon,
    color::rgba_to_u8,
    tokens::{
        chrome::{NARROW_RAIL_SPACE_GLYPH, SINGLE_SIDEBAR, SLEEPING_TAB_OPACITY},
        library::LIBRARY,
        tabs::FOLDER,
        workspace::WORKSPACE_FOOTER,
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
    },
    drag_threshold_px,
    header::render_single_sidebar_header,
    sidebar::{
        favorites_grid::FavoritesGridState,
        tab_drag::{
            DisplayedRow, DragPhase, DragPressInfo, DragSource, DropTarget, TabDragState,
            edge_scroll_delta, folder_child_index, folder_order_at, gpui_bounds_to_rect,
            list_target, neighbours_at, render_drag_overlay, section_at,
        },
        tab_row::{SplitPaneView, TabRow, render_site_icon},
        workspace_swipe::WorkspaceSwipeController,
    },
    workspace::space_creation::SidebarSpaceCreation,
};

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
    favorite_ids: Vec<TabId>,
    favorites: FavoritesGridState,
    favorites_bounds_cell: Rc<RefCell<Option<Bounds<Pixels>>>>,
    drag: TabDragState,
    escape_subscription: Option<Subscription>,
    activation_subscription: Option<(WindowId, Subscription)>,
    autoscroll_active: bool,
    swipe: WorkspaceSwipeController,
    list_scroll: UniformListScrollHandle,
    footer_scroll: ScrollHandle,
    library_sprite: Entity<SpriteIcon>,
    library_hovered: bool,
    hover_width: f32,
    last_sprite_style: Option<([u8; 4], u32, bool, bool)>,
    title_ellipsis: EllipsisCache,
    address_ellipsis: EllipsisCache,
    space_creation: Entity<SidebarSpaceCreation>,
    caption_controls: Rc<RefCell<CaptionControlsCollector>>,
    _signal_subscription: Subscription,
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
        let sprite_px: f32 = LIBRARY.button_sprite_size.into();
        let sprite_size = px(sprite_px * LIBRARY.button_sprite_scale);
        let library_sprite = cx.new(|_| SpriteIcon::new(Sprite::Library, sprite_size));
        let space_creation =
            cx.new(|cx| SidebarSpaceCreation::new(session.clone(), Rc::clone(&browser), host, cx));
        let space_creation_release = space_creation.clone();
        cx.on_release(move |_, cx| {
            space_creation_release.update(cx, |sc, cx| sc.destroy(cx));
        })
        .detach();
        let signal_subscription = cx.observe(signal, |this, _, cx| {
            this.sync_from_store(cx);
            cx.notify();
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
            favorite_ids: Vec::new(),
            favorites: FavoritesGridState::default(),
            favorites_bounds_cell: Rc::new(RefCell::new(None)),
            drag: TabDragState::new(false),
            escape_subscription: None,
            activation_subscription: None,
            autoscroll_active: false,
            swipe: WorkspaceSwipeController::default(),
            list_scroll: UniformListScrollHandle::new(),
            footer_scroll: ScrollHandle::new(),
            library_sprite,
            library_hovered: false,
            hover_width: -1.0,
            last_sprite_style: None,
            title_ellipsis: EllipsisCache::with_capacity(64),
            address_ellipsis: EllipsisCache::single(),
            space_creation,
            caption_controls,
            _signal_subscription: signal_subscription,
            _editors_subscription: editors_subscription,
        }
    }

    #[must_use]
    pub(crate) fn library_sprite(&self) -> Entity<SpriteIcon> {
        self.library_sprite.clone()
    }

    fn request(&self, cx: &mut Context<Self>, call: impl FnOnce(&dyn Browser, &mut App) + 'static) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| call(browser.as_ref(), cx));
    }

    /// Cancels any active drag without requesting or holding focus
    /// (`tab_list_drag.cpp:852-885`, AGENTS focus rule 9).
    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if !self.drag.is_active() {
            return;
        }
        let was_dragging = self.drag.is_dragging();
        self.escape_subscription = None;
        self.autoscroll_active = false;
        self.drag.clear();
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
        let (window_active, presented, dragged_missing) = {
            let session = session_entity.read(cx);
            self.layout = session.layout();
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

            self.displayed_rows.clear();
            let folders = store.folders();
            let pages = store.multi_page();
            for row in self.sections.folder_rows() {
                match row.kind {
                    FolderRowKind::Folder(id) => {
                        if let Some(folder) = folders.find(id) {
                            self.displayed_rows.push(DisplayedRow::Folder {
                                id,
                                depth: row.depth,
                                collapsed: folder.collapsed,
                                parent: folder.parent,
                            });
                        }
                    }
                    FolderRowKind::Tab(id) => {
                        let folder_id = store.tabs().find(id).and_then(|t| t.folder);
                        let panes = split_panes_array(pages, id);
                        self.displayed_rows.push(DisplayedRow::Tab {
                            id,
                            folder: folder_id,
                            depth: row.depth,
                            split_panes: panes,
                        });
                    }
                }
            }

            let has_folders = !self.sections.folder_rows().is_empty();
            let has_pinned = !self.sections.pinned().is_empty();
            if has_folders && has_pinned {
                self.displayed_rows.push(DisplayedRow::PinnedHeader);
            }
            for row in self.sections.pinned() {
                let panes = split_panes_array(pages, row.id);
                self.displayed_rows.push(DisplayedRow::Tab {
                    id: row.id,
                    folder: None,
                    depth: 0,
                    split_panes: panes,
                });
            }
            if has_folders || has_pinned {
                self.displayed_rows.push(DisplayedRow::TodayHeader);
            }
            self.displayed_rows.push(DisplayedRow::NewTabRow);
            for row in self.sections.today() {
                let panes = split_panes_array(pages, row.id);
                self.displayed_rows.push(DisplayedRow::Tab {
                    id: row.id,
                    folder: None,
                    depth: 0,
                    split_panes: panes,
                });
            }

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
            )
        };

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

        let sidebar_width = self.layout.sidebar.width;
        if (sidebar_width - self.hover_width).abs() > 0.5 {
            self.hover_width = sidebar_width;
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.set_tab_preview_delay(
                        sidebar_width,
                        sidebar_metrics::COLLAPSED_WIDTH,
                        sidebar_metrics::DEFAULT_WIDTH,
                        cx,
                    );
                });
            });
        }

        if self.drag.is_active()
            && (!self.layout.sidebar_visible
                || !window_active
                || !presented
                || dragged_missing
                || fav_removed)
        {
            self.cancel_drag(cx);
        }
    }

    fn dismiss_tab_preview(&self, cx: &mut Context<Self>) {
        if let Some(session) = self.session.upgrade() {
            cx.defer(move |cx| {
                session.update(cx, |s, cx| s.dismiss_tab_preview(true, cx));
            });
        }
    }

    fn arm_drag_press(&mut self, info: DragPressInfo, cx: &mut Context<Self>) {
        self.dismiss_tab_preview(cx);
        self.drag.press(info);
        cx.notify();
    }

    fn begin_drag(&mut self, pointer: GpuiPoint<Pixels>, cx: &mut Context<Self>) {
        let Some(source) = self.drag.source else {
            self.drag.clear();
            return;
        };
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
        self.escape_subscription = Some(cx.intercept_keystrokes(move |event, _window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                drop(weak.update(cx, SidebarChrome::cancel_drag));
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

        if self.drag.phase == DragPhase::Pressed {
            let threshold = drag_threshold_px(cx);
            if !self
                .drag
                .past_threshold(event.position, window.scale_factor(), threshold)
            {
                return;
            }
            self.begin_drag(event.position, cx);
        }

        self.drag.pointer = event.position;
        self.update_drag_target(cx);
        self.maybe_step_autoscroll(window, cx);
        cx.notify();
    }

    fn update_drag_target(&mut self, cx: &Context<Self>) {
        let Some(source) = self.drag.source else {
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };

        self.drag
            .recorder
            .borrow_mut()
            .retain_below(self.displayed_rows.len());

        if let Some(bounds) = *self.favorites_bounds_cell.borrow() {
            self.favorites.set_bounds(bounds);
        }

        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        let pointer = self.drag.pointer;

        let target = {
            let recorder = self.drag.recorder.borrow();
            let in_surface = recorder.surface_bounds.is_none_or(|b| {
                pointer.x >= b.origin.x
                    && pointer.y >= b.origin.y
                    && pointer.x < b.origin.x + b.size.width
                    && pointer.y < b.origin.y + b.size.height
            });
            if !in_surface {
                DropTarget::None
            } else if self.favorites.dragging()
                && let Some(slot) = self.favorites.slot_at_window_point(pointer, &theme)
            {
                DropTarget::Essentials { slot }
            } else {
                let slots = recorder.measured_slots();
                let session = session_entity.read(cx);
                let store = session.store();
                let rtl = store.window().right_to_left;
                let pt = Point {
                    x: f32::from(pointer.x),
                    y: f32::from(pointer.y),
                };
                list_target(
                    pt,
                    false,
                    self.layout.sidebar_icon_only,
                    rtl,
                    source,
                    self.drag.pane,
                    &self.displayed_rows,
                    &slots,
                    store.folders(),
                    |dragged, target_tab| session.split_drop_at(dragged, target_tab),
                )
            }
        };

        self.drag.target = target;
        let gap = match target {
            DropTarget::Essentials { slot } => Some(slot),
            DropTarget::None
            | DropTarget::List { .. }
            | DropTarget::Folder { .. }
            | DropTarget::Split { .. }
            | DropTarget::SplitBlocked { .. } => None,
        };
        self.favorites.show_gap(gap, &theme, animate);
        self.drag.show_tile = matches!(target, DropTarget::Essentials { .. })
            || matches!(source, DragSource::Essential(_));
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
                        this.update_drag_target(cx);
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
        let folders = session.read(cx).store().folders();
        let mut subfolders = Vec::new();
        subfolders_in_order(folders.folders(), container, &mut subfolders);
        let own_tabs: Vec<TabId> = self
            .sections
            .folder_tabs()
            .iter()
            .filter(|row| row.folder == Some(container))
            .map(|row| row.id)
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

    fn on_drag_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.update_drag_target(cx);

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

        let dropped_in_essentials = matches!(target, DropTarget::Essentials { .. });
        self.escape_subscription = None;
        self.autoscroll_active = false;
        self.drag.clear();
        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        self.favorites
            .end_drag(dropped_in_essentials, &theme, animate);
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
            pane: target_pane, ..
        } = target
            && let Some(tab) = dragged_tab
        {
            session_entity.update(cx, |s, cx| s.drop_tab_to_split(tab, target_pane, cx));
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

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.touch_phase == gpui::TouchPhase::Cancelled {
            self.cancel_drag(cx);
        }
        if self.drag.is_dragging() {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let swipe_enabled = session_entity
            .read(cx)
            .layout_prefs()
            .flags
            .has(LayoutFlag::WorkspaceSwipe);
        let theme = cx.theme().clone();
        let animate = theme.animations_enabled(cx);
        let line_height = f32::from(theme.spacing.tab_height);
        let viewport = self.drag.recorder.borrow().surface_bounds.map_or_else(
            || {
                (
                    self.layout.sidebar.width.max(1.0),
                    self.layout.sidebar.height.max(1.0),
                )
            },
            |b| (f32::from(b.size.width), f32::from(b.size.height)),
        );
        let inputs = self.swipe.on_scroll_wheel(
            event,
            line_height,
            viewport,
            swipe_enabled,
            animate,
            &theme,
        );
        let mut consumed = false;
        for input in inputs.into_iter().flatten() {
            let step_consumed =
                session_entity.update(cx, |s, cx| s.handle_workspace_swipe(input, cx));
            consumed |= step_consumed;
        }
        if consumed {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn sync_library_sprite_colors(&mut self, window: &Window, cx: &mut Context<Self>) {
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
        if self.library_hovered == *hovered {
            return;
        }
        self.library_hovered = *hovered;
        let theme = cx.theme();
        let animations = theme.animations_enabled(cx);
        let duration_ms = theme
            .duration(if *hovered {
                LIBRARY.button_hover_ms
            } else {
                LIBRARY.button_unhover_ms
            })
            .as_secs_f32()
            * 1000.0;
        let target = if *hovered {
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
        let now = Instant::now();
        self.favorites.prune_settled(now);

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
                let is_dragged = self.favorites.dragged() == Some(id);
                let origin = self.favorites.cell_origin(idx, theme);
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
                    move |bounds, _, _| {
                        *tile_bounds_paint.borrow_mut() = Some(bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0();
                let marker = containers.marker(id, tab.space, hide_default);
                let container_color = (marker.a() > 0).then(|| core_color_to_rgba(marker));

                Some(
                    div()
                        .id(("essential", id.get()))
                        .role(Role::Tab)
                        .aria_label(title)
                        .aria_selected(is_active)
                        .absolute()
                        .left(px(origin.x + dx))
                        .top(px(origin.y + dy))
                        .w(px(cell_w.max(0.0)))
                        .h(px(cell_h.max(0.0)))
                        .rounded(radius)
                        .border(border_w)
                        .border_color(border_color)
                        .bg(bg)
                        .hover(move |s| s.bg(hover_bg))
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
                        .opacity(if is_dragged { 0.0 } else { 1.0 })
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                                // Essentials activate on press (`favorites_grid.cpp:225`)
                                // and arm drag in case the pointer crosses threshold.
                                this.request(cx, move |browser, cx| browser.activate_tab(id, cx));
                                let (tile_origin, w, h) = tile_bounds_cell.borrow().map_or(
                                    (event.position, cell_w, cell_h),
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
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, _event, _window, cx| {
                                this.request(cx, move |browser, cx| browser.close_tab(id, cx));
                            }),
                        )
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
                                theme.chrome_ink.icon
                            },
                            IconSurface::Chrome,
                            theme.spacing.icon_size,
                        )))
                        .into_any_element(),
                )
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

    fn list_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(session_entity) = self.session.upgrade() else {
            return Vec::new();
        };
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
        let row_height = if narrow_rail && icon_only {
            px(sidebar_metrics::NARROW_RAIL_TILE)
        } else {
            theme.resolve_row_height(theme.spacing.tab_height)
        };
        let slot_h = row_height + theme.spacing.tab_gap;
        let font_size = theme.scale_font(theme.typography.size);
        let font = Font {
            family: theme.typography.family.clone(),
            ..Font::default()
        };
        let color = theme.chrome_ink.text.into();

        let sidebar_pad: f32 = theme.spacing.sidebar_padding.into();
        let tab_pad: f32 = theme.spacing.tab_padding.into();
        let icon_w: f32 = theme.spacing.icon_size.into();
        let gap: f32 = theme.spacing.tab_icon_gap.into();
        let close_w: f32 = theme.spacing.close_button_size.into();
        let base_avail_text = (self.layout.sidebar.width
            - 2.0 * sidebar_pad
            - tab_pad
            - tab_pad * 0.5
            - icon_w
            - close_w
            - 2.0 * gap)
            .max(0.0);

        let ellipsis = &mut self.title_ellipsis;
        let mut out = Vec::with_capacity(range.len());

        for slot_index in range {
            let Some(&row) = self.displayed_rows.get(slot_index) else {
                continue;
            };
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
                    let name = SharedString::from(folder.name.clone());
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
                    let radius = theme.resolve_radius(theme.radii.tab);
                    let provider = match folder.live_kind {
                        LiveFolderProvider::Off => LiveFolderProviderKind::None,
                        LiveFolderProvider::Rss => LiveFolderProviderKind::Rss,
                        LiveFolderProvider::PullRequests | LiveFolderProvider::Issues => {
                            LiveFolderProviderKind::GitHub
                        }
                    };
                    let folder_icon = FolderIcon::new(("folder-icon", id.get()))
                        .open(!collapsed)
                        .active(contains_active)
                        .provider(provider)
                        .size(FOLDER.size)
                        .animate(theme.animations_enabled(cx))
                        .glyph(
                            (!folder.glyph.is_empty())
                                .then(|| SharedString::from(folder.glyph.clone())),
                        );

                    let row_bounds: Rc<RefCell<Option<Bounds<Pixels>>>> =
                        Rc::new(RefCell::new(None));
                    let row_bounds_paint = Rc::clone(&row_bounds);
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            *row_bounds_paint.borrow_mut() = Some(bounds);
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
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

                    out.push(
                        div()
                            .id(("folder-slot", id.get()))
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .child(
                                div()
                                    .id(("folder", id.get()))
                                    .role(Role::Button)
                                    .aria_label(name.clone())
                                    .relative()
                                    .h(row_height)
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .when(icon_only, Styled::justify_center)
                                    .when(!icon_only, |el| {
                                        el.gap(theme.spacing.tab_icon_gap)
                                            .pl(px(inset))
                                            .pr(theme.spacing.tab_padding)
                                    })
                                    .rounded(radius)
                                    .bg(bg)
                                    .when(!highlighted, |el| el.hover(move |s| s.bg(hover)))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this,
                                                  event: &gpui::MouseDownEvent,
                                                  _window,
                                                  cx| {
                                                cx.stop_propagation();
                                                if let Some(s) = this.session.upgrade() {
                                                    let row_bounds = *row_bounds_right.borrow();
                                                    let pos = event.position;
                                                    s.update(cx, |s, cx| {
                                                        let anchor = row_bounds.map_or_else(
                                                            || s.surface_point_to_frame(true, pos),
                                                            |b| s.surface_bounds_to_frame(true, b),
                                                        );
                                                        s.request_folder_menu(id, anchor, cx);
                                                    });
                                                }
                                            },
                                        ),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this,
                                                  event: &gpui::MouseDownEvent,
                                                  _window,
                                                  cx| {
                                                if !this.layout.sidebar_icon_only {
                                                    let (origin, w, h) =
                                                        row_bounds_down.borrow().map_or(
                                                            (
                                                                event.position,
                                                                200.0,
                                                                f32::from(row_height),
                                                            ),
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
                                                                x: f32::from(
                                                                    event.position.x - origin.x,
                                                                ),
                                                                y: f32::from(
                                                                    event.position.y - origin.y,
                                                                ),
                                                            },
                                                            width: w,
                                                            height: h,
                                                        },
                                                        cx,
                                                    );
                                                }
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.drag.is_dragging() {
                                            return;
                                        }
                                        let next_collapsed = !collapsed;
                                        this.request(cx, move |browser, cx| {
                                            let cmd = FolderCommand {
                                                kind: FolderCommandKind::Collapse,
                                                folder: Some(id),
                                                collapsed: next_collapsed,
                                                ..FolderCommand::default()
                                            };
                                            drop(browser.folder_command(&cmd, cx));
                                        });
                                    }))
                                    .child(probe)
                                    .child(folder_icon)
                                    .when(!icon_only, |el| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .font_family(theme.typography.family.clone())
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_size(font_size)
                                                .text_color(theme.chrome_ink.text)
                                                .child(name),
                                        )
                                    }),
                            )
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
                    let avail_text = (base_avail_text - (inset - tab_pad).max(0.0)).max(0.0);
                    let display_title = if icon_only || avail_text <= 0.0 {
                        title.clone()
                    } else {
                        ellipsis.truncate(&title, px(avail_text), font_size, &font, color, window)
                    };
                    let marker = containers.marker(id, tab.space, hide_default);
                    let container_color = (marker.a() > 0).then(|| core_color_to_rgba(marker));

                    let pane_views: Vec<SplitPaneView> = if split_group.is_some() {
                        split_panes
                            .into_iter()
                            .flatten()
                            .filter_map(|pane_id| {
                                let p_tab = tabs_state.find(pane_id)?;
                                let pane_hover_entity = cx.entity().downgrade();
                                let pane_hover_session = self.session.clone();
                                Some(SplitPaneView {
                                    id: pane_id,
                                    title: SharedString::from(Arc::clone(&p_tab.title)),
                                    favicon: p_tab
                                        .favicon
                                        .and_then(|img_id| session.resolve_image(img_id)),
                                    active: active == Some(pane_id),
                                    on_activate: Box::new(cx.listener(move |this, _, _, cx| {
                                        if this.drag.is_dragging() {
                                            return;
                                        }
                                        this.request(cx, move |browser, cx| {
                                            browser.activate_tab(pane_id, cx);
                                        });
                                    })),
                                    on_hover: Some(Box::new(
                                        move |hovered, bounds, _window, cx| {
                                            if hovered {
                                                let dragging = pane_hover_entity
                                                    .read_with(cx, |this, _| {
                                                        this.drag.is_dragging()
                                                    })
                                                    .unwrap_or(false);
                                                if dragging {
                                                    return;
                                                }
                                                let Some(bounds) = bounds else {
                                                    return;
                                                };
                                                if let Some(s) = pane_hover_session.upgrade() {
                                                    s.update(cx, |s, cx| {
                                                        let anchor =
                                                            s.surface_bounds_to_frame(true, bounds);
                                                        s.schedule_tab_preview(
                                                            pane_id, anchor, true, cx,
                                                        );
                                                    });
                                                }
                                            } else if let Some(s) = pane_hover_session.upgrade() {
                                                s.update(cx, |s, cx| {
                                                    s.note_tab_preview_exit(pane_id, cx);
                                                });
                                            }
                                        },
                                    )),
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
                    let row_elem = TabRow::new(id, slot_index, title, display_title)
                        .favicon(favicon)
                        .active(is_active)
                        .sleeping(gray_sleeping && tab.flags.has(TabFlag::Sleeping))
                        .crashed(tab.flags.has(TabFlag::Crashed))
                        .attention(tab.flags.has(TabFlag::Attention))
                        .icon_only(icon_only, narrow_rail)
                        .depth_inset(inset)
                        .container_color(container_color)
                        .position(slot_index + 1, total_tabs.max(1))
                        .split_panes(pane_views)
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
                        .on_activate(cx.listener(move |this, _, _, cx| {
                            if this.drag.is_dragging() {
                                return;
                            }
                            this.request(cx, move |browser, cx| browser.activate_tab(id, cx));
                        }))
                        .on_close(cx.listener(move |this, _, _, cx| {
                            this.request(cx, move |browser, cx| browser.close_tab(id, cx));
                        }))
                        .on_middle_click(cx.listener(move |this, _, _, cx| {
                            this.request(cx, move |browser, cx| browser.close_tab(id, cx));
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
                            .when(!icon_only, |el| {
                                el.child(
                                    div()
                                        .font_family(theme.typography.family.clone())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(theme.scale_font(theme.typography.size_small))
                                        .text_color(theme.chrome_ink.muted)
                                        .child(t!("sidebar-pinned")),
                                )
                            })
                            .when(icon_only, |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .h(theme.spacing.separator_thickness)
                                        .bg(theme.palette.separator),
                                )
                            })
                            .into_any_element(),
                    );
                }
                DisplayedRow::TodayHeader => {
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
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
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(theme.spacing.tab_padding)
                            .child(probe)
                            .when(!icon_only, |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .h(theme.spacing.separator_thickness)
                                        .bg(theme.palette.separator),
                                )
                                .child(
                                    div()
                                        .font_family(theme.typography.family.clone())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(theme.scale_font(theme.typography.size_small))
                                        .text_color(theme.chrome_ink.muted)
                                        .child(t!("library-today")),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(theme.spacing.separator_thickness)
                                        .bg(theme.palette.separator),
                                )
                            })
                            .when(icon_only, |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .h(theme.spacing.separator_thickness)
                                        .bg(theme.palette.separator),
                                )
                            })
                            .into_any_element(),
                    );
                }
                DisplayedRow::NewTabRow => {
                    let rec_paint = Rc::clone(&recorder);
                    let probe = canvas(
                        move |bounds, _, _| {
                            rec_paint.borrow_mut().record_slot(
                                slot_index,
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
                    let label = t!("sidebar-new-tab");
                    let radius = theme.resolve_radius(theme.radii.tab);
                    out.push(
                        div()
                            .id("sidebar-new-tab-slot")
                            .relative()
                            .h(slot_h)
                            .pb(theme.spacing.tab_gap)
                            .child(probe)
                            .child(
                                div()
                                    .id("sidebar-new-tab")
                                    .role(Role::Button)
                                    .aria_label(label.clone())
                                    .h(row_height)
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .when(icon_only, Styled::justify_center)
                                    .when(!icon_only, |el| {
                                        el.gap(theme.spacing.tab_icon_gap)
                                            .pl(theme.spacing.tab_padding)
                                            .pr(theme.spacing.new_tab_padding_end)
                                    })
                                    .rounded(radius)
                                    .hover(move |style| style.bg(hover))
                                    // The "New tab opens" setting decides
                                    // (`shell.cpp:522-546`).
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(session) = this.session.upgrade() {
                                            cx.defer(move |cx| {
                                                session.update(cx, ShellSession::open_launcher);
                                            });
                                        }
                                    }))
                                    .child(
                                        IconView::new(Icon::Role(IconRole::Add))
                                            .size(theme.spacing.icon_size)
                                            .color(theme.chrome_ink.icon)
                                            .surface(IconSurface::Chrome),
                                    )
                                    .when(!icon_only, |el| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(theme.typography.family.clone())
                                                .text_size(font_size)
                                                .text_color(theme.chrome_ink.muted)
                                                .child(label),
                                        )
                                    }),
                            )
                            .into_any_element(),
                    );
                }
            }
        }

        out
    }

    fn render_workspace_row(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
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
            .map_or(theme.chrome_ink.icon, |s| core_color_to_rgba(s.color));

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
        div()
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
            .hover(move |style| style.bg(hover))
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
                        .text_color(theme.chrome_ink.muted)
                        .child(name),
                )
                .child(
                    IconView::new(Icon::Role(IconRole::ChevronDown))
                        .size(theme.spacing.icon_size)
                        .color(theme.chrome_ink.muted)
                        .surface(IconSurface::Chrome),
                )
            })
            .into_any_element()
    }

    fn render_footer(&self, creating_space: bool, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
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
            .flex_none()
            .size(theme.spacing.button_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(button_radius)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| {
                this.request(cx, Browser::toggle_library);
            }))
            .map(|el| match library_chrome {
                Some((visual, hover)) => el.child(visual).on_hover(move |event, window, cx| {
                    sprite_hover(event, window, cx);
                    hover(event, window, cx);
                }),
                None => el.child(self.library_sprite.clone()).on_hover(sprite_hover),
            });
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
                .size(theme.spacing.button_size)
                .icon_size(theme.spacing.icon_size)
                .color(theme.chrome_ink.icon)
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

        let high_contrast = theme.system.high_contrast;
        let active_bg = theme.palette.tab_active;
        let session_entity = self.session.upgrade();
        let session_ref = session_entity.as_ref().map(|s| s.read(cx));
        let spaces = session_ref.map_or(&[][..], |s| s.store().workspaces().spaces());
        let active_space_id = session_ref.and_then(|s| s.store().workspaces().active());
        let swipe_enabled =
            session_ref.is_some_and(|s| s.layout_prefs().flags.has(LayoutFlag::WorkspaceSwipe));

        let space_buttons: Vec<AnyElement> = spaces
            .iter()
            .filter_map(|space| {
                let id = space.id?;
                let is_active = active_space_id == Some(id);
                let indicator = if space.glyph.is_empty() {
                    NARROW_RAIL_SPACE_GLYPH
                } else {
                    space.glyph.as_str()
                };
                let family = glyph_font_family(indicator, theme);
                let tint = if !high_contrast && space.color.a() > 0 {
                    core_color_to_rgba(space.color)
                } else {
                    theme.chrome_ink.icon
                };
                let opacity = if is_active || high_contrast {
                    1.0
                } else {
                    WORKSPACE_FOOTER.inactive_opacity
                };
                let label = SharedString::from(space.name.clone());
                Some(
                    div()
                        .id(("space-switch", id.get()))
                        .role(Role::Button)
                        .aria_label(label)
                        .aria_selected(is_active)
                        .flex_none()
                        .size(WORKSPACE_FOOTER.button_size)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(button_radius)
                        .when(is_active && high_contrast, |el| el.bg(active_bg))
                        .hover(move |style| style.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request(cx, move |browser, cx| browser.select_space(id, cx));
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                if let Some(s) = this.session.upgrade() {
                                    s.update(cx, |s, cx| {
                                        let anchor = s.surface_point_to_frame(true, event.position);
                                        let _ = s.request_menu(
                                            MenuKind::Space,
                                            id.get(),
                                            anchor,
                                            event.modifiers.shift,
                                            cx,
                                        );
                                    });
                                }
                            }),
                        )
                        .child(
                            div()
                                .font_family(family)
                                .text_size(WORKSPACE_FOOTER.icon_size)
                                .text_color(tint)
                                .opacity(opacity)
                                .child(SharedString::from(indicator.to_owned())),
                        )
                        .into_any_element(),
                )
            })
            .collect();

        // Footer Space strip scrolls horizontally when WorkspaceSwipe is OFF
        // (`sidebar_chrome.cpp:191-194, 322-323`); disables horizontal scroll
        // when WorkspaceSwipe is ON so swipes over the footer switch Spaces.
        let footer_scroll = self.footer_scroll.clone();
        let footer_strip = div()
            .id("sidebar-workspace-footer-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .when(!swipe_enabled, |el| {
                let handle = footer_scroll.clone();
                el.overflow_x_scroll()
                    .track_scroll(&footer_scroll)
                    .on_scroll(move |event, _window, cx| {
                        let (dx, dy) = match event.delta {
                            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                            ScrollDelta::Lines(l) => (l.x * 28.0, l.y * 28.0),
                            ScrollDelta::Pages(p) => {
                                let b = handle.bounds();
                                (
                                    p.x * f32::from(b.size.width),
                                    p.y * f32::from(b.size.height),
                                )
                            }
                        };
                        let delta = if dx.abs() > 0.01 { dx } else { dy };
                        if delta.abs() < 0.01 {
                            return;
                        }
                        let cur = handle.offset();
                        let max_x = f32::from(handle.max_offset().x).max(0.0);
                        let next_x = (f32::from(cur.x) + delta).clamp(-max_x, 0.0);
                        if (next_x - f32::from(cur.x)).abs() > 0.01 {
                            handle.set_offset(point(px(next_x), cur.y));
                            cx.stop_propagation();
                        }
                    })
            })
            .when(swipe_enabled, Styled::overflow_hidden)
            .child(
                div()
                    .flex_none()
                    .mx_auto()
                    .flex()
                    .items_center()
                    .gap(WORKSPACE_FOOTER.gap)
                    .children(space_buttons),
            );

        div()
            .relative()
            .flex_none()
            .h(theme.spacing.toolbar_height)
            .w_full()
            .flex()
            .items_center()
            .child(library_button)
            .child(footer_strip)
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
                if !window.is_window_active() && this.drag.is_active() {
                    this.cancel_drag(cx);
                }
            });
            self.activation_subscription = Some((window_id, sub));
        }

        self.sync_library_sprite_colors(window, cx);

        let (swipe_offset, swipe_animating) = self.swipe.sample_offset(Instant::now());
        if swipe_animating {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            });
        }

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
                    guard.begin_sidebar_pass(bounds.origin);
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

        let list_recorder = Rc::clone(&self.drag.recorder);
        let list_probe = canvas(
            move |bounds, _, _| {
                list_recorder.borrow_mut().list_bounds = Some(bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let drag_overlay = if self.drag.is_dragging() {
            let recorder = self.drag.recorder.borrow();
            let slots = recorder.measured_slots();
            let origin = recorder
                .surface_bounds
                .map_or_else(GpuiPoint::default, |b| b.origin);
            let rtl = self
                .session
                .upgrade()
                .is_some_and(|s| s.read(cx).store().window().right_to_left);
            let tile_size = self.favorites.cell_size(theme);
            render_drag_overlay(&self.drag, &slots, origin, tile_size, rtl, theme)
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

        root.child(self.render_workspace_row(cx))
            .children(essentials)
            .child(
                div()
                    .flex_none()
                    .h(theme.spacing.separator_thickness)
                    .mx(theme.spacing.separator_inset)
                    .my(px(4.0))
                    .bg(theme.palette.separator),
            )
            .child(
                div()
                    .id("sidebar-tab-list")
                    .role(Role::TabList)
                    .aria_label(t!("sidebar-tabs"))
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
                    .child(list_probe)
                    .child(
                        div().relative().left(px(swipe_offset)).size_full().child(
                            uniform_list(
                                "sidebar-tabs",
                                count,
                                cx.processor(|this, range: Range<usize>, window, cx| {
                                    this.list_rows(range, window, cx)
                                }),
                            )
                            .track_scroll(&self.list_scroll)
                            .size_full(),
                        ),
                    ),
            )
            .children(
                self.session
                    .upgrade()
                    .map(|session| session.read(cx).media_deck()),
            )
            .child(self.render_footer(false, cx))
            .children(drag_overlay)
            .into_any_element()
    }
}

impl Render for SidebarChrome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let single_header = (self.layout.toolbar_layout == ToolbarLayout::Single).then(|| {
            let nav = self
                .session
                .upgrade()
                .map_or_default(|s| s.read(cx).nav_state().clone());
            render_single_sidebar_header(
                &self.browser,
                &self.session,
                &self.layout,
                &nav,
                &mut self.address_ellipsis,
                &self.caption_controls,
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

fn glyph_font_family(glyph: &str, theme: &kr_ui::Theme) -> SharedString {
    let mut chars = glyph.chars();
    let is_pua = matches!(
        (chars.next(), chars.next()),
        (Some(ch), None) if ('\u{E000}'..='\u{F8FF}').contains(&ch)
    );
    if is_pua {
        theme.typography.icon_family.clone()
    } else {
        theme.typography.emoji_family.clone()
    }
}

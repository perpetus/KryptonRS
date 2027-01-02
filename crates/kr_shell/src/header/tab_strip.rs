//! Horizontal tab strip entity supporting Classic, Compact, and Dynamic
//! layouts with grouped containers (`Essentials`, folders, loose `Pinned`),
//! attached active tab shapes, concave `activeFlare` paths, Essential active
//! borders, icon-only content rules, and shared `sidebar::tab_drag`
//! (`horizontal = true`) (ported from `tab_list.cpp`, `tab_list.hpp`,
//! `tab_list_folders.cpp`, `tab_list_split.cpp`, and `tab_list_drag.cpp`).

mod drag_page;
mod keyboard;

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Corners, DispatchPhase, Div, Entity, Font, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point as GpuiPoint, Render,
    Rgba, Role, SharedString, Stateful, Subscription, Task, WeakEntity, Window, WindowId, canvas,
    div, px,
};
use kr_core::{
    core::{
        flags::Flags,
        geometry::Point,
        ids::{FolderId, TabId},
    },
    layout::horizontal_layout::{
        HorizontalTabWidths, TabRowContent, extra_alert_close_padding, horizontal_tab_content,
        horizontal_tab_height, horizontal_tab_widths_for,
    },
    metrics::horizontal_tabs::{TAB_PINNED_WIDTH, TAB_STANDARD_WIDTH},
    model::{
        appearance::AppearanceFlag,
        folder::{FolderCommand, FolderCommandKind},
        layout::TabLayout,
        menu::MenuKind,
        multi_page::split::MAX_SPLIT_MEMBERS,
        tab_drop::TabDropSection,
        tabs::TabFlag,
        window::WindowFlag,
    },
    presentation::{
        folders::FolderRowKind,
        multi_page::SplitDrop,
        tabs::{TabSections, gray_sleeping_tabs},
    },
    state::store::drag::TabDrop,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ContainerMarker, ContainerMarkerOrientation, EllipsisCache, FadeText,
    FadeTextCache, FocusStop, HoverFill, HoverLink, Icon, IconButton,
    tokens::{
        chrome::{ICON_PACKS, SLEEPING_TAB_OPACITY},
        motion::SIDEBAR_DROP_PUBLICATION_MS,
        tabs::HORIZONTAL_TABS,
    },
};

use self::keyboard::StripKeys;
use crate::{
    Browser, DirtySignal, ShellSession,
    chrome::{
        backdrop::core_color_to_rgba,
        caption_controls::{CaptionControlsCollector, schedule_caption_publish},
    },
    drag_threshold_px,
    header::{
        ToolbarColors, compact_tab_strip_width,
        tab_closing::HorizontalTabClosing,
        tab_icon_slot::{TabIconAnimations, render_alert_indicator, render_tab_icon_slot},
        tab_motion::TabWidthAnimator,
        tab_strip_shapes::{
            FlarePathCache, FolderChipLayout, measure_folder_chip_width, render_attached_flares,
            render_attached_shape, render_folder_chip,
        },
        top_chrome::render_new_tab_button,
    },
    sidebar::{
        pinned_reset,
        tab_drag::{
            DisplayedRow, DragPhase, DragPressInfo, DragSlotKey, DragSource, DropTarget,
            TabDragState, list_target, neighbours_at, render_drag_overlay, section_at,
            split_preview::{PreviewLook, SplitPreviews},
        },
        tab_row::{SplitPaneView, TabRow, middle_only},
    },
};

/// Strip container group membership (`StripGroup` in `tab_list.hpp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StripGroup {
    Essentials,
    Folder,
    Pinned,
    None,
}

/// Container slot assignment for one horizontal row (`tab_list.cpp:924-950`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StripSlot {
    group: StripGroup,
    first: bool,
    last: bool,
}

impl Default for StripSlot {
    fn default() -> Self {
        Self {
            group: StripGroup::None,
            first: false,
            last: false,
        }
    }
}

/// Entity owning horizontal tab strip drag state, slot grouping, folder chip
/// width cache, flare path cache, and retained ellipsis cache across Classic,
/// Compact, and Dynamic layouts.
pub(crate) struct HorizontalTabStrip {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    sections: TabSections,
    displayed_rows: Vec<DisplayedRow>,
    slots: Vec<StripSlot>,
    essentials_end: usize,
    pinned_end: usize,
    keys: StripKeys,
    drag: TabDragState,
    split: SplitPreviews,
    /// The split a drop asked for: the dragged tab, its new neighbour, and the
    /// end of the wait for the browser.
    awaited_split: Option<(TabId, TabId, Task<()>)>,
    escape_subscription: Option<Subscription>,
    activation_subscription: Option<(WindowId, Subscription)>,
    tab_ellipsis: EllipsisCache,
    title_fade_cache: FadeTextCache,
    closing: HorizontalTabClosing,
    closing_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    width_motion: TabWidthAnimator,
    icon_anims: TabIconAnimations,
    /// Tells each close button when its tab lights up.
    close_links: HashMap<TabId, HoverLink>,
    last_widths: HorizontalTabWidths,
    last_regular_count: usize,
    last_regular_available: f32,
    last_preferred_width: f32,
    last_viewport_w: f32,
    hover_width: f32,
    last_active_tab: Option<TabId>,
    last_layout: TabLayout,
    last_rtl: bool,
    pending_animate: bool,
    /// The window whose next frame ticks the animations. A window that gets
    /// hidden meanwhile has no next frame, and the strip moves to another one.
    animation_scheduled: Option<WindowId>,
    chip_width_cache: HashMap<(String, u32), f32>,
    flare_cache: Rc<RefCell<FlarePathCache>>,
    caption_controls: Rc<RefCell<CaptionControlsCollector>>,
    _signal_subscription: Subscription,
}

impl HorizontalTabStrip {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        signal: &Entity<DirtySignal>,
        caption_controls: Rc<RefCell<CaptionControlsCollector>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let signal_subscription = cx.observe(signal, |this, _, cx| {
            this.sync_from_store(cx);
            cx.notify();
        });
        Self {
            session,
            browser,
            sections: TabSections::default(),
            displayed_rows: Vec::new(),
            slots: Vec::new(),
            essentials_end: 0,
            pinned_end: 0,
            keys: StripKeys::new(cx),
            drag: TabDragState::new(true),
            split: SplitPreviews::default(),
            awaited_split: None,
            escape_subscription: None,
            activation_subscription: None,
            tab_ellipsis: EllipsisCache::with_capacity(64),
            title_fade_cache: FadeTextCache::with_capacity(256),
            closing: HorizontalTabClosing::default(),
            closing_bounds: Rc::new(RefCell::new(None)),
            width_motion: TabWidthAnimator::default(),
            icon_anims: TabIconAnimations::default(),
            close_links: HashMap::new(),
            last_widths: HorizontalTabWidths::default(),
            last_regular_count: 0,
            last_regular_available: 0.0,
            last_preferred_width: 0.0,
            last_viewport_w: 0.0,
            hover_width: -1.0,
            last_active_tab: None,
            last_layout: TabLayout::Vertical,
            last_rtl: false,
            pending_animate: false,
            animation_scheduled: None,
            chip_width_cache: HashMap::new(),
            flare_cache: Rc::new(RefCell::new(FlarePathCache::default())),
            caption_controls,
            _signal_subscription: signal_subscription,
        }
    }

    fn tick_animations(&mut self, cx: &mut Context<Self>) {
        self.animation_scheduled = None;
        let now = Instant::now();
        let width_changed = self.width_motion.tick(now);
        let icon_changed = self.icon_anims.tick(now);
        if width_changed || icon_changed {
            cx.notify();
        }
    }

    pub(crate) const fn is_closing_active(&self) -> bool {
        self.closing.is_active()
    }

    pub(crate) fn on_closing_mouse_move(&mut self, pos: GpuiPoint<Pixels>, cx: &mut Context<Self>) {
        if let Some(bounds) = *self.closing_bounds.borrow() {
            self.closing.set_watched_bounds(bounds);
        }
        if self.closing.on_pointer_move(pos, self.last_rtl) {
            self.pending_animate = true;
            cx.notify();
        }
    }

    /// Handles a mouse-initiated tab close (close button or middle-click),
    /// entering host closing mode so rapid closes keep tab widths locked
    /// (`horizontal_tab_closing_helper.cc:113-149, 223-309`).
    fn close_tab_from_mouse(
        &mut self,
        tab_id: TabId,
        origin: kr_core::command::CommandOrigin,
        cx: &mut Context<Self>,
    ) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (is_essential, is_active, is_last_visible, removed_width) = {
            let session = session_entity.read(cx);
            let store = session.store();
            let tabs = store.tabs();
            let pages = store.multi_page();
            let active_tab = pages.presented_tab(tabs.active());
            let is_essential = tabs
                .find(tab_id)
                .is_some_and(|t| t.flags.has(TabFlag::Favorite));
            let is_active = if let Some(group) = pages.split_for_tab(tab_id) {
                active_tab.is_some_and(|a| group.tabs().contains(&a))
            } else {
                active_tab == Some(tab_id)
            };
            let last_regular = self.displayed_rows.iter().rev().find_map(|row| match *row {
                DisplayedRow::Tab { id, .. }
                    if tabs
                        .find(id)
                        .is_some_and(|t| !t.flags.has(TabFlag::Favorite)) =>
                {
                    Some(id)
                }
                DisplayedRow::Tab { .. }
                | DisplayedRow::Folder { .. }
                | DisplayedRow::PinnedHeader
                | DisplayedRow::TodayHeader
                | DisplayedRow::NewTabRow => None,
            });
            let is_last_visible = last_regular == Some(tab_id);
            let width = if is_essential {
                f32::from(HORIZONTAL_TABS.tab_pinned_width)
            } else {
                let fallback = if is_active {
                    self.last_widths.active
                } else {
                    self.last_widths.inactive
                };
                self.width_motion.width_for(tab_id, fallback)
            };
            (is_essential, is_active, is_last_visible, width)
        };

        if !session_entity.update(cx, |session, cx| {
            session.dispatch_mouse_close(tab_id, origin, cx)
        }) {
            return;
        }
        if !self.closing.is_active() && !is_essential {
            self.closing.maybe_enter(
                self.last_regular_count,
                self.last_regular_available,
                self.last_preferred_width,
            );
        }
        let exited = self.closing.on_tab_will_close(
            is_essential,
            is_active,
            is_last_visible,
            false,
            self.last_regular_count,
            removed_width + 2.0 * f32::from(cx.theme().spacing.tab_inset),
            self.last_widths.inactive + 2.0 * f32::from(cx.theme().spacing.tab_inset),
            self.last_regular_available,
        );
        if exited {
            self.pending_animate = true;
        }
        cx.notify();
    }

    /// Window-space bounds of the tab pill or folder chip a title editor
    /// anchors to (`TabList::TabRenameAnchor`, `tab_list.cpp:64-72`).
    pub(crate) fn rename_anchor(
        &self,
        target: crate::session::rename::RenameTarget,
    ) -> Option<Bounds<Pixels>> {
        use crate::session::rename::RenameTarget;
        let index = self.displayed_rows.iter().position(|row| match target {
            RenameTarget::Tab(tab) => row.tab_id() == Some(tab),
            RenameTarget::Folder(folder) => row.folder_id() == Some(folder),
        })?;
        let recorder = self.drag.recorder.borrow();
        let slot = recorder.slot(index, *self.displayed_rows.get(index)?)?;
        Some(Bounds::new(
            gpui::point(px(slot.bounds.x), px(slot.bounds.y)),
            gpui::size(px(slot.bounds.width), px(slot.bounds.height)),
        ))
    }

    pub(crate) fn session(&self) -> WeakEntity<ShellSession> {
        self.session.clone()
    }

    pub(crate) fn caption_controls(&self) -> Rc<RefCell<CaptionControlsCollector>> {
        Rc::clone(&self.caption_controls)
    }

    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if !self.drag.is_active() && !self.drag.shows_ghost() {
            return;
        }
        self.escape_subscription = None;
        self.drag.leave_page(&self.browser, cx);
        self.drag.clear();
        self.follow_split(cx);
        cx.notify();
    }

    fn request(&self, cx: &mut Context<Self>, call: impl FnOnce(&dyn Browser, &mut App) + 'static) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| call(browser.as_ref(), cx));
    }

    /// Rebuilds the horizontal section order (`Essentials -> Folders -> Pinned
    /// -> Regular`) and assigns grouped container slots (`AssignStripSlots`,
    /// `tab_list.cpp:924-950`). Cancels drag on deactivation/hide/removal.
    fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (
            window_active,
            presented,
            dragged_missing,
            layout_tabs,
            regular_count,
            active_tab,
            rtl,
        ) = {
            let session = session_entity.read(cx);
            let store = session.store();
            let layout = session.layout();
            let active_space = store.workspaces().active();
            self.sections.rebuild(
                store.tabs(),
                store.folders(),
                store.multi_page(),
                active_space,
                layout.tabs,
            );

            self.displayed_rows.clear();
            let pages = store.multi_page();
            let folders = store.folders();
            let push_tab = |out: &mut Vec<DisplayedRow>, id: TabId, depth: usize| {
                let mut panes = [None; MAX_SPLIT_MEMBERS];
                if let Some(group) = pages.split_for_tab(id) {
                    for (slot, &member) in panes.iter_mut().zip(group.tabs().iter()) {
                        *slot = Some(member);
                    }
                }
                let folder = store.tabs().find(id).and_then(|t| t.folder);
                out.push(DisplayedRow::Tab {
                    id,
                    folder,
                    depth,
                    split_panes: panes,
                });
            };

            // Horizontal strip section order (`tab_list.cpp:924-939`,
            // `tab_list_drag.cpp:887-891`):
            // Essentials -> Folders -> Pinned -> Regular.
            for row in self.sections.favorites() {
                push_tab(&mut self.displayed_rows, row.id, 0);
            }
            self.essentials_end = self.displayed_rows.len();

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
                        push_tab(&mut self.displayed_rows, id, row.depth);
                    }
                }
            }
            let folders_end = self.displayed_rows.len();

            for row in self.sections.pinned() {
                push_tab(&mut self.displayed_rows, row.id, 0);
            }
            self.pinned_end = self.displayed_rows.len();

            for row in self.sections.today() {
                push_tab(&mut self.displayed_rows, row.id, 0);
            }

            // `AssignStripSlots` (`tab_list.cpp:924-949`).
            self.slots.clear();
            self.slots
                .resize(self.displayed_rows.len(), StripSlot::default());
            assign_group(
                &mut self.slots,
                0,
                self.essentials_end,
                StripGroup::Essentials,
            );
            let mut start = self.essentials_end;
            for i in (self.essentials_end + 1)..folders_end {
                if let Some(DisplayedRow::Folder { depth: 0, .. }) = self.displayed_rows.get(i) {
                    assign_group(&mut self.slots, start, i, StripGroup::Folder);
                    start = i;
                }
            }
            assign_group(&mut self.slots, start, folders_end, StripGroup::Folder);
            assign_group(
                &mut self.slots,
                folders_end,
                self.pinned_end,
                StripGroup::Pinned,
            );

            let missing = self
                .drag
                .dragged_tab()
                .is_some_and(|id| store.tabs().find(id).is_none());
            let regular_count = self
                .displayed_rows
                .iter()
                .filter(|row| match **row {
                    DisplayedRow::Tab { id, .. } => store
                        .tabs()
                        .find(id)
                        .is_some_and(|t| !t.flags.has(TabFlag::Favorite)),
                    DisplayedRow::Folder { .. }
                    | DisplayedRow::PinnedHeader
                    | DisplayedRow::TodayHeader
                    | DisplayedRow::NewTabRow => false,
                })
                .count();
            let active_tab = store.multi_page().presented_tab(store.tabs().active());
            (
                store.window().window.flags.has(WindowFlag::Active),
                session.presented(),
                missing,
                layout.tabs,
                regular_count,
                active_tab,
                store.window().right_to_left,
            )
        };

        let horizontal_mode = layout_tabs != TabLayout::Vertical;
        if regular_count != self.last_regular_count {
            if regular_count > self.last_regular_count {
                let _ = self.closing.exit();
            }
            self.pending_animate = true;
            self.last_regular_count = regular_count;
        }
        if active_tab != self.last_active_tab {
            self.pending_animate = true;
            self.last_active_tab = active_tab;
        }
        if layout_tabs != self.last_layout || !window_active || !presented {
            let _ = self.closing.exit();
            self.last_layout = layout_tabs;
        }
        self.last_rtl = rtl;

        let made = self
            .awaited_split
            .as_ref()
            .is_some_and(|(dragged, beside, _)| {
                let pages = session_entity.read(cx).store().multi_page();
                pages
                    .split_for_tab(*beside)
                    .is_some_and(|group| group.tabs().contains(dragged))
            });
        if made {
            self.awaited_split = None;
            self.split.clear();
        }

        self.drag
            .recorder
            .borrow_mut()
            .retain_below(self.displayed_rows.len());

        if (self.drag.is_active() || self.drag.shows_ghost())
            && (!window_active || !presented || dragged_missing || !horizontal_mode)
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
        if self.closing.exit() {
            self.pending_animate = true;
        }
        self.dismiss_tab_preview(cx);
        self.drag.begin(pointer);
        let weak = cx.entity().downgrade();
        self.escape_subscription = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                drop(weak.update(cx, |this, cx| {
                    this.escape_subscription = None;
                    let animate = cx.theme().animations_enabled(cx);
                    this.drag.leave_page(&this.browser, cx);
                    this.drag
                        .return_ghost(animate, window, cx, |this| &mut this.drag);
                    this.follow_split(cx);
                    cx.notify();
                }));
            }
        }));
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.drag.is_active() {
            return;
        }
        if !event.dragging() {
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
        self.update_target(window, cx);
        self.offer_to_page(window, cx);
        let retained = self.drag.move_ghost(window, cx);
        if starting || !retained || previous != (self.drag.target, self.drag.shape) {
            cx.notify();
        }
    }

    fn update_target(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(source) = self.drag.source else {
            return;
        };
        let mut target = self.target_at_pointer(source, true, cx);
        let row = match target {
            DropTarget::Split { row, .. } => Some(row),
            DropTarget::None
            | DropTarget::Essentials { .. }
            | DropTarget::List { .. }
            | DropTarget::Folder { .. }
            | DropTarget::SplitBlocked { .. } => None,
        };
        let rests = self.drag.rests_on(
            row,
            window,
            cx,
            |this| &mut this.drag,
            |this, window, cx| {
                this.update_target(window, cx);
                this.drag.move_ghost(window, cx);
                cx.notify();
            },
        );
        if row.is_some() && !rests {
            target = self.target_at_pointer(source, false, cx);
        }
        self.drag.target = target;
        self.drag
            .reshape(cx.theme().animations_enabled(cx), Instant::now());
        self.follow_split(cx);
    }

    /// Opens the tab under the drag for a split, or closes it again.
    fn follow_split(&mut self, cx: &App) {
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        self.split.follow(
            &self.drag,
            &self.displayed_rows,
            animate,
            theme,
            Instant::now(),
        );
    }

    /// Keeps the tab open for a dropped one until the browser made the split.
    fn await_split(&mut self, dragged: TabId, beside: TabId, window: &Window, cx: &Context<Self>) {
        let theme = cx.theme();
        if !theme.animations_enabled(cx) {
            self.split.clear();
            return;
        }
        let wait = theme.duration(SIDEBAR_DROP_PUBLICATION_MS);
        let timeout = cx.spawn_in(window, async move |weak, cx| {
            cx.background_executor().timer(wait).await;
            drop(weak.update(cx, |this, cx| {
                this.awaited_split = None;
                this.follow_split(cx);
                cx.notify();
            }));
        });
        self.awaited_split = Some((dragged, beside, timeout));
    }

    /// What a drop at the pointer would do, with splits among it or not.
    fn target_at_pointer(&self, source: DragSource, splits: bool, cx: &App) -> DropTarget {
        let Some(session_entity) = self.session.upgrade() else {
            return DropTarget::None;
        };
        let pointer = self.drag.pointer;
        let mut recorder = self.drag.recorder.borrow_mut();
        let in_surface = recorder.surface_bounds.is_none_or(|b| {
            pointer.x >= b.origin.x
                && pointer.y >= b.origin.y
                && pointer.x < b.origin.x + b.size.width
                && pointer.y < b.origin.y + b.size.height
        });
        if !in_surface {
            return DropTarget::None;
        }
        let slots = recorder.measured_slots(&self.displayed_rows, None);
        let session = session_entity.read(cx);
        let store = session.store();
        let rtl = store.window().right_to_left;
        list_target(
            Point {
                x: f32::from(pointer.x),
                y: f32::from(pointer.y),
            },
            true,
            false,
            rtl,
            source,
            self.drag.pane,
            &self.displayed_rows,
            slots,
            store.folders(),
            |dragged, beside| {
                if splits {
                    session.split_drop_at(dragged, beside)
                } else {
                    SplitDrop::Reorder
                }
            },
        )
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.drag.is_active() {
            return;
        }
        if self.drag.phase == DragPhase::Pressed {
            self.drag.clear();
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }

        self.drag.pointer = event.position;
        self.update_target(window, cx);
        if self.drop_on_page(window, cx) {
            return;
        }

        let dragged_tab = self.drag.dragged_tab();
        let pane = self.drag.pane;
        let target = self.drag.target;

        let ((neighbours, section), folder_dest) = match target {
            DropTarget::List {
                position, folder, ..
            } => (
                (
                    neighbours_at(
                        position,
                        true,
                        self.essentials_end,
                        self.pinned_end,
                        dragged_tab,
                        pane,
                        &self.displayed_rows,
                    ),
                    section_at(
                        position,
                        true,
                        self.essentials_end,
                        self.pinned_end,
                        dragged_tab,
                        &self.displayed_rows,
                    ),
                ),
                folder,
            ),
            DropTarget::Folder { folder } => (((None, None), TabDropSection::Keep), Some(folder)),
            DropTarget::None
            | DropTarget::Essentials { .. }
            | DropTarget::Split { .. }
            | DropTarget::SplitBlocked { .. } => (((None, None), TabDropSection::Keep), None),
        };

        self.escape_subscription = None;
        if matches!(target, DropTarget::None | DropTarget::SplitBlocked { .. }) {
            let animate = cx.theme().animations_enabled(cx);
            self.drag.move_ghost(window, cx);
            self.drag
                .return_ghost(animate, window, cx, |this| &mut this.drag);
        } else {
            self.drag.clear();
        }
        if !matches!(target, DropTarget::Split { .. }) {
            self.follow_split(cx);
        }
        cx.notify();

        let Some(tab) = pane.or(dragged_tab) else {
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };

        if let DropTarget::Split {
            pane: beside, side, ..
        } = target
        {
            self.await_split(tab, beside, window, cx);
            session_entity.update(cx, |s, cx| s.drop_tab_to_split(tab, beside, side, cx));
            return;
        }

        if let DropTarget::Folder { .. } = target
            && let Some(folder) = folder_dest
        {
            if let Some(detached_pane) = pane {
                session_entity.update(cx, |s, cx| {
                    s.detach_split_pane_then(
                        detached_pane,
                        move |s, cx| s.drop_tab_to_folder(tab, folder, cx),
                        cx,
                    );
                });
            } else {
                session_entity.update(cx, |s, cx| s.drop_tab_to_folder(tab, folder, cx));
            }
            return;
        }

        if matches!(target, DropTarget::List { .. }) {
            let drop = TabDrop {
                tab,
                previous: neighbours.0,
                next: neighbours.1,
                section,
                displayed_space: None,
            };
            if let Some(detached_pane) = pane {
                session_entity.update(cx, |s, cx| {
                    s.detach_split_pane_then(detached_pane, move |s, cx| s.drop_tab(drop, cx), cx);
                });
            } else {
                session_entity.update(cx, |s, cx| s.drop_tab(drop, cx));
            }
        }
    }
}

impl Render for HorizontalTabStrip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                    if this.closing.exit() {
                        this.pending_animate = true;
                        cx.notify();
                    }
                }
            });
            self.activation_subscription = Some((window_id, sub));
        }

        let Some(session_entity) = self.session.upgrade() else {
            return div().into_any_element();
        };

        let (layout, seamless_page_color, chat) = {
            let s = session_entity.read(cx);
            (
                s.layout(),
                s.seamless_page_color(),
                s.chat_toggle().is_some(),
            )
        };
        if layout.tabs == TabLayout::Vertical {
            return div().into_any_element();
        }

        let theme = cx.theme().clone();
        let (strip_width, row_height) = if layout.tabs == TabLayout::Compact {
            (
                compact_tab_strip_width(&layout, chat, &theme),
                layout.navigation.height,
            )
        } else {
            (layout.tab_strip.width, layout.tab_strip.height)
        };

        let new_tab_extent =
            f32::from(theme.spacing.button_size) + 2.0 * f32::from(theme.spacing.button_margin);
        let tabs_viewport_w = (strip_width - new_tab_extent).max(0.0);

        let colors = ToolbarColors::resolve(
            &theme,
            seamless_page_color,
            layout.seamless_toolbar && layout.tabs != TabLayout::Classic,
        );

        let font_size = theme.scale_font(theme.typography.size);
        let font = Font {
            family: theme.typography.family.clone(),
            ..Font::default()
        };

        // Measure folder chip widths cleanly before running `LayoutHorizontalRows`
        // (`tab_list.cpp:952-1002`).
        let mut chip_widths: Vec<(FolderId, String, f32)> = Vec::new();
        {
            let session = session_entity.read(cx);
            let folders = session.store().folders();
            for row in &self.displayed_rows {
                if let DisplayedRow::Folder { id, .. } = *row
                    && let Some(folder) = folders.find(id)
                {
                    chip_widths.push((id, folder.name.clone(), 0.0));
                }
            }
        }
        for (_, name, w) in &mut chip_widths {
            *w = measure_folder_chip_width(
                &mut self.chip_width_cache,
                name,
                &font,
                font_size,
                &theme,
                window,
            );
        }
        let chip_width_for = |target: FolderId| -> f32 {
            chip_widths
                .iter()
                .find(|(id, _, _)| *id == target)
                .map_or(0.0, |(_, _, w)| *w)
        };

        let session = session_entity.read(cx);
        let store = session.store();
        let tabs_state = store.tabs();
        let pages = store.multi_page();
        let containers = store.containers();
        let hide_default = store
            .settings()
            .appearance()
            .flags
            .has(AppearanceFlag::HideDefaultContainerMarkers);
        let gray_sleeping = gray_sleeping_tabs(store.settings().appearance().flags);
        let active_tab = pages.presented_tab(tabs_state.active());
        let rtl = store.window().right_to_left;

        // `LayoutHorizontalRows` (`tab_list.cpp:972-1003`): share only the
        // remaining space after Essentials (`tabPinnedWidth = 40`), folder
        // chips, and container margins through `horizontal_tab_widths_for`.
        let h = HORIZONTAL_TABS;
        let tab_inset = f32::from(theme.spacing.tab_inset);
        let group_gap = f32::from(h.group_gap);
        let group_padding = f32::from(h.group_padding);
        let flare = f32::from(h.active_flare);
        let pinned_w = f32::from(h.tab_pinned_width);

        let mut fixed = 0.0_f32;
        let mut regular_count = 0_usize;
        let mut has_active = false;
        for (idx, row) in self.displayed_rows.iter().enumerate() {
            let slot = self.slots.get(idx).copied().unwrap_or_default();
            fixed += if slot.group == StripGroup::None {
                2.0 * tab_inset
            } else {
                (if slot.first { group_gap } else { 0.0 })
                    + (if slot.last { group_gap } else { 0.0 })
            };
            match *row {
                DisplayedRow::Folder { id, .. } => {
                    fixed += chip_width_for(id);
                }
                DisplayedRow::Tab { id, .. } => {
                    if let Some(tab) = tabs_state.find(id) {
                        if tab.flags.has(TabFlag::Favorite) {
                            fixed += pinned_w;
                        } else {
                            regular_count += 1;
                            let row_active = if let Some(group) = pages.split_for_tab(id) {
                                active_tab.is_some_and(|a| group.tabs().contains(&a))
                            } else {
                                active_tab == Some(id)
                            };
                            has_active |= row_active;
                        }
                    }
                }
                DisplayedRow::PinnedHeader
                | DisplayedRow::TodayHeader
                | DisplayedRow::NewTabRow => {}
            }
        }
        let available_for_regular =
            (tabs_viewport_w - fixed + (regular_count as f32) * 2.0 * tab_inset).max(0.0);
        let total_preferred_width = (regular_count as f32) * (TAB_STANDARD_WIDTH + 2.0 * tab_inset);
        if self.closing.on_after_removal(total_preferred_width) {
            self.pending_animate = true;
        }
        let effective_available = self
            .closing
            .override_available_width()
            .map_or(available_for_regular, |locked| {
                locked.min(available_for_regular)
            });
        let widths = horizontal_tab_widths_for(effective_available, regular_count, has_active);
        let resized = (tabs_viewport_w - self.last_viewport_w).abs() > 0.5;
        let animate_widths = self.pending_animate && !resized && !self.drag.is_active();
        self.pending_animate = false;
        self.last_viewport_w = tabs_viewport_w;
        self.last_widths = widths;
        self.last_regular_count = regular_count;
        self.last_regular_available = available_for_regular;
        self.last_preferred_width = total_preferred_width;

        let now = Instant::now();
        let mut width_targets: Vec<(TabId, f32)> = Vec::with_capacity(regular_count);
        for row in &self.displayed_rows {
            if let DisplayedRow::Tab { id, .. } = *row
                && let Some(tab) = tabs_state.find(id)
                && !tab.flags.has(TabFlag::Favorite)
            {
                let row_active = if let Some(group) = pages.split_for_tab(id) {
                    active_tab.is_some_and(|a| group.tabs().contains(&a))
                } else {
                    active_tab == Some(id)
                };
                width_targets.push((
                    id,
                    if row_active {
                        widths.active
                    } else {
                        widths.inactive
                    },
                ));
            }
        }
        self.width_motion
            .sync_targets(&width_targets, animate_widths, now);
        self.icon_anims
            .retain_tabs(|tid| tabs_state.find(tid).is_some());
        self.close_links
            .retain(|tid, _| tabs_state.find(*tid).is_some());

        let strip_h = row_height.max(0.0);
        let base_tab_h = horizontal_tab_height(strip_h, layout.look.metrics());
        let tab_radius = theme.resolve_radius(theme.radii.tab);
        let group_radius = theme.corner(|corners| corners.row, h.group_radius);
        let total = self.displayed_rows.len();

        let stop = self.key_stop(session, window);
        let recorder = Rc::clone(&self.drag.recorder);
        let caption_collector = Rc::clone(&self.caption_controls);
        let ellipsis = &mut self.tab_ellipsis;
        let title_fade_cache = &mut self.title_fade_cache;
        let icon_anims = &mut self.icon_anims;
        let close_links = &mut self.close_links;
        let width_motion = &self.width_motion;
        let flare_cache = Rc::clone(&self.flare_cache);
        let browser_for_mute = Rc::clone(&self.browser);
        let accent_color = theme.accent;

        // The strip clips, so the rectangle stays inside the row.
        let with_focus = |key: DragSlotKey, row: Stateful<Div>, radius: Pixels| {
            if stop == Some(key) {
                FocusStop::new(row, radius)
                    .inset()
                    .handle(self.keys.handle().clone())
                    .into_any_element()
            } else {
                row.into_any_element()
            }
        };
        let strip_elements: Vec<AnyElement> = self
            .displayed_rows
            .iter()
            .enumerate()
            .filter_map(|(slot_index, &row)| {
                let slot = self.slots.get(slot_index).copied().unwrap_or_default();
                let grouped = slot.group != StripGroup::None;
                let pad = if grouped { group_padding } else { 0.0 };
                let pill_h = (base_tab_h - 2.0 * pad).max(0.0);
                let group_h = pill_h + 2.0 * pad;
                let outer_ml = if grouped {
                    if slot.first { h.group_gap } else { px(0.0) }
                } else {
                    theme.spacing.tab_inset
                };
                let outer_mr = if grouped {
                    if slot.last { h.group_gap } else { px(0.0) }
                } else {
                    theme.spacing.tab_inset
                };

                let group_fill = grouped.then(|| {
                    let top = ((strip_h - group_h) / 2.0).max(0.0);
                    let r_left = if slot.first { group_radius } else { px(0.0) };
                    let r_right = if slot.last { group_radius } else { px(0.0) };
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(top))
                        .h(px(group_h))
                        .bg(colors.field)
                        .rounded_tl(r_left)
                        .rounded_bl(r_left)
                        .rounded_tr(r_right)
                        .rounded_br(r_right)
                });

                match row {
                    DisplayedRow::Folder { id, collapsed, .. } => {
                        let folder = store.folders().find(id)?;
                        let width = chip_width_for(id);
                        let raw_name = SharedString::from(folder.name.clone());
                        let chip = render_folder_chip(
                            FolderChipLayout {
                                slot_index,
                                id,
                                collapsed,
                                width,
                                strip_h,
                                pill_h,
                                outer_ml,
                                outer_mr,
                                pad,
                                tab_radius,
                                group_fill,
                            },
                            raw_name,
                            colors,
                            &theme,
                            &font,
                            font_size,
                            ellipsis,
                            &recorder,
                            &caption_collector,
                            window,
                            cx.listener(move |this, _, _, cx| {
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
                            }),
                        );
                        Some(with_focus(DragSlotKey::Folder(id), chip, tab_radius))
                    }
                    DisplayedRow::Tab { id, .. } => {
                        let tab = tabs_state.find(id)?;
                        let is_essential = tab.flags.has(TabFlag::Favorite);
                        let is_active = if let Some(group) = pages.split_for_tab(id) {
                            active_tab.is_some_and(|a| group.tabs().contains(&a))
                        } else {
                            active_tab == Some(id)
                        };
                        // `Attached` (`tab_list.hpp:283-287`): active horizontal
                        // tab attached to lower strip/page, except Essentials
                        // in Compact layout.
                        let attached = layout.tabs != TabLayout::Vertical
                            && is_active
                            && (layout.tabs != TabLayout::Compact || !is_essential);

                        let target_width = if is_essential {
                            pinned_w
                        } else if is_active {
                            widths.active
                        } else {
                            widths.inactive
                        };
                        let width = if is_essential {
                            pinned_w
                        } else {
                            width_motion.width_for(id, target_width)
                        };
                        let favicon = tab.favicon.and_then(|img_id| session.resolve_image(img_id));
                        let drag_favicon = favicon.clone();
                        let icon_state = icon_anims.sync_tab(id, tab.flags, favicon.is_some(), now);
                        let audio = icon_state.has_showing_alert();
                        let content: TabRowContent = if is_essential {
                            TabRowContent {
                                icon: true,
                                audio: false,
                                close: false,
                                centered: true,
                            }
                        } else {
                            horizontal_tab_content(width, is_active, audio)
                        };

                        let side_margin = pad.max(if attached { flare } else { 0.0 });
                        let raw_title = SharedString::from(Arc::clone(&tab.title));
                        let drag_title = raw_title.clone();

                        let pad_in: f32 = theme.spacing.tab_padding.into();
                        let icon_w: f32 = theme.spacing.icon_size.into();
                        let gap: f32 = theme.spacing.tab_icon_gap.into();
                        let close_w: f32 = theme.spacing.close_button_size.into();
                        let extra_alert_pad =
                            extra_alert_close_padding(width, content.audio, content.close);
                        let text_w = (width
                            - 2.0 * side_margin
                            - pad_in * 1.5
                            - if content.icon { icon_w + gap } else { 0.0 }
                            - if content.audio {
                                icon_w + gap + extra_alert_pad
                            } else {
                                0.0
                            }
                            - if content.close { close_w + gap } else { 0.0 })
                        .max(0.0);

                        let text_color = if is_active {
                            theme.palette.text
                        } else {
                            colors.text
                        };
                        let icon_color = if is_active {
                            theme.palette.icon
                        } else {
                            colors.icon
                        };
                        let content_opacity = if gray_sleeping
                            && tab.flags.has(TabFlag::Sleeping)
                            && !is_active
                            && !theme.system.high_contrast
                        {
                            SLEEPING_TAB_OPACITY
                        } else {
                            1.0
                        };
                        let title_fade = (!content.centered
                            && text_w > 0.0
                            && !raw_title.is_empty())
                        .then(|| title_fade_cache.shape(&raw_title, font_size, &font, window));

                        let marker = containers.marker(id, tab.space, hide_default);
                        let container_color = (marker.a() > 0).then(|| core_color_to_rgba(marker));

                        let pill_bounds: Rc<RefCell<Option<Bounds<Pixels>>>> =
                            Rc::new(RefCell::new(None));
                        let pill_bounds_paint = Rc::clone(&pill_bounds);
                        let rec_paint = Rc::clone(&recorder);
                        let cap_paint = Rc::clone(&caption_collector);
                        let probe = canvas(
                            move |bounds, _, _| {
                                *pill_bounds_paint.borrow_mut() = Some(bounds);
                                rec_paint.borrow_mut().record_slot(
                                    slot_index,
                                    DragSlotKey::Tab(id),
                                    bounds,
                                    true,
                                    [None; MAX_SPLIT_MEMBERS],
                                );
                                cap_paint.borrow_mut().push_horizontal_tab(bounds);
                            },
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .inset_0();
                        let pill_bounds_down = Rc::clone(&pill_bounds);
                        let pill_bounds_hover = Rc::clone(&pill_bounds);
                        let hover_entity = cx.entity().downgrade();
                        let hover_session = self.session.clone();
                        let hover = colors.hover;

                        let shape_fill = theme.palette.tab_active;
                        let halo_color = if is_active {
                            shape_fill
                        } else {
                            theme.palette.gradient_base
                        };
                        let attached_shape = attached.then(|| {
                            render_attached_shape(pill_h, strip_h, tab_radius, shape_fill)
                        });

                        let attached_flares = attached
                            .then(|| render_attached_flares(Rc::clone(&flare_cache), shape_fill));

                        let split_width = px((width - 2.0 * side_margin).max(0.0));
                        let look = PreviewLook {
                            height: px(pill_h),
                            indent: px(0.0),
                            icon_only: false,
                            horizontal: true,
                            fills: !attached,
                            ink: theme.chrome_ink,
                        };
                        if let Some(opening) =
                            self.split
                                .render(row, session, look, &theme, Instant::now())
                        {
                            let cap = Rc::clone(&caption_collector);
                            let probe = canvas(
                                move |bounds, window, _| {
                                    cap.borrow_mut()
                                        .push_horizontal_tab(window.visual_bounds(bounds));
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .inset_0();
                            return Some(
                                div()
                                    .relative()
                                    .flex_none()
                                    .ml(outer_ml)
                                    .mr(outer_mr)
                                    .w(px(width))
                                    .h(px(strip_h))
                                    .flex()
                                    .items_center()
                                    .children(group_fill)
                                    .children(attached_shape)
                                    .children(attached_flares)
                                    .child(probe)
                                    .child(div().w(split_width).mx(px(side_margin)).child(opening))
                                    .into_any_element(),
                            );
                        }

                        if let Some(group) = pages.split_for_tab(id) {
                            let drag_owner = cx.weak_entity();
                            let drag_session = self.session.clone();
                            let split_panes = group
                                .tabs()
                                .iter()
                                .filter_map(|&pane| {
                                    let tab = tabs_state.find(pane)?;
                                    let marker = containers.marker(pane, tab.space, hide_default);
                                    Some(SplitPaneView {
                                        id: pane,
                                        title: SharedString::from(Arc::clone(&tab.title)),
                                        favicon: tab
                                            .favicon
                                            .and_then(|icon| session.resolve_image(icon)),
                                        active: active_tab == Some(pane),
                                        container_color: (marker.a() > 0)
                                            .then(|| core_color_to_rgba(marker)),
                                        session: self.session.clone(),
                                        on_activate: Some(Box::new(cx.listener(
                                            move |this, _, _, cx| {
                                                if !this.drag.is_dragging() {
                                                    this.request(cx, move |browser, cx| {
                                                        browser.activate_tab(pane, cx);
                                                    });
                                                }
                                            },
                                        ))),
                                    })
                                })
                                .collect();
                            let cap = Rc::clone(&caption_collector);
                            let probe = canvas(
                                move |bounds, windows, _| {
                                    cap.borrow_mut()
                                        .push_horizontal_tab(windows.visual_bounds(bounds));
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .inset_0();
                            let split = TabRow::new(id, slot_index, raw_title, None)
                                .active(is_active)
                                .position(slot_index + 1, total)
                                .horizontal_split(split_width, px(pill_h), attached)
                                .split_panes(split_panes)
                                .recorder(Rc::clone(&recorder))
                                .on_drag_press(move |pane, pos, origin, width, height, _, cx| {
                                    let Some(pane_id) = pane else {
                                        return;
                                    };
                                    let Some(session) = drag_session.upgrade() else {
                                        return;
                                    };
                                    let live = session.read(cx);
                                    let Some(tab) = live.store().tabs().find(pane_id) else {
                                        return;
                                    };
                                    let label = SharedString::from(Arc::clone(&tab.title));
                                    let favicon =
                                        tab.favicon.and_then(|icon| live.resolve_image(icon));
                                    drop(drag_owner.update(cx, |this, cx| {
                                        this.arm_drag_press(
                                            DragPressInfo {
                                                source: DragSource::Tab(id),
                                                pane,
                                                label,
                                                favicon,
                                                origin: pos,
                                                grab: Point {
                                                    x: f32::from(pos.x - origin.x),
                                                    y: f32::from(pos.y - origin.y),
                                                },
                                                width,
                                                height,
                                            },
                                            cx,
                                        );
                                    }));
                                });
                            return Some(
                                div()
                                    .id(("h-split-tab", id.get()))
                                    .relative()
                                    .flex_none()
                                    .ml(outer_ml)
                                    .mr(outer_mr)
                                    .w(px(width))
                                    .h(px(strip_h))
                                    .flex()
                                    .items_center()
                                    .children(group_fill)
                                    .children(attached_shape)
                                    .children(attached_flares)
                                    .child(probe)
                                    .child(div().w(split_width).mx(px(side_margin)).child(split))
                                    .into_any_element(),
                            );
                        }
                        let icon = content.icon.then(|| {
                            div().flex_none().child(render_tab_icon_slot(
                                favicon,
                                &icon_state,
                                tab.flags.has(TabFlag::Attention),
                                icon_color,
                                accent_color,
                                halo_color,
                                colors.surface,
                                theme.spacing.icon_size,
                                content_opacity,
                                rtl,
                                now,
                            ))
                        });
                        let mute_browser = Rc::clone(&browser_for_mute);
                        let alert_indicator = content
                            .audio
                            .then(|| {
                                render_alert_indicator(
                                    id,
                                    &icon_state,
                                    is_active,
                                    width,
                                    theme.spacing.icon_size,
                                    icon_color,
                                    accent_color,
                                    colors.surface,
                                    content_opacity,
                                    move |target_tab, muted, _window, cx| {
                                        let browser = Rc::clone(&mute_browser);
                                        let mask = Flags::from_bits(TabFlag::Muted as u32);
                                        let values = if muted { mask } else { Flags::EMPTY };
                                        cx.defer(move |cx| {
                                            browser.set_tab_flags(target_tab, mask, values, cx);
                                        });
                                    },
                                )
                            })
                            .flatten();
                        let rename =
                            session.inline_rename(crate::session::rename::RenameTarget::Tab(id));
                        let title_elem = if let Some(editor) = rename {
                            Some(div().flex_1().min_w_0().child(editor))
                        } else {
                            title_fade.map(|(line, three_chars, four_chars)| {
                                div().flex_1().min_w_0().overflow_hidden().child(
                                    FadeText::new(
                                        line,
                                        text_color,
                                        font_size,
                                        px(pill_h),
                                        three_chars,
                                        four_chars,
                                    )
                                    .rtl(rtl)
                                    .opacity(content_opacity),
                                )
                            })
                        };
                        let reset =
                            (!content.centered && session.can_reset_pinned_tab(id)).then(|| {
                                pinned_reset::strip_button(
                                    id,
                                    icon_color,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(session) = this.session.upgrade() {
                                            session.update(cx, |session, cx| {
                                                session.reset_pinned_tab(id, cx);
                                            });
                                        }
                                    }),
                                    cx,
                                )
                            });
                        let close_link =
                            (!is_active).then(|| close_links.entry(id).or_default().clone());
                        let close = content.close.then(|| {
                            div()
                                .flex_none()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    IconButton::new(
                                        ("h-close-tab", id.get()),
                                        Icon::Close,
                                        t!("sidebar-close-tab"),
                                    )
                                    .size(theme.spacing.close_button_size)
                                    .icon_size(ICON_PACKS.tab_close_size)
                                    .color(icon_color)
                                    .when_some(close_link.clone(), IconButton::revealed_by)
                                    .when(is_active, IconButton::tab_stop)
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.close_tab_from_mouse(
                                                id,
                                                crate::session::commands::click_origin(
                                                    event.modifiers(),
                                                ),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                        });

                        // `tab_list.cpp:509-515` & `1700-1709`:
                        // Attached row background is transparent (`RowShape` owns fill);
                        // unattached active Essential gets `favorite_active_border`.
                        let transparent = Rgba {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        };
                        let pill_bg = if is_active && !attached {
                            shape_fill
                        } else {
                            transparent
                        };
                        let pill_border = if is_essential && is_active && !attached {
                            theme.palette.favorite_active_border
                        } else {
                            transparent
                        };

                        let tab_row = div()
                            .id(("h-tab", id.get()))
                            .role(Role::Tab)
                            .aria_label(raw_title)
                            .aria_selected(is_active)
                            .aria_position_in_set(slot_index + 1)
                            .aria_size_of_set(total)
                            .relative()
                            .flex_none()
                            .ml(outer_ml)
                            .mr(outer_mr)
                            .w(px(width))
                            .h(px(strip_h))
                            .flex()
                            .items_center()
                            .children(group_fill)
                            .children(attached_shape)
                            .children(attached_flares)
                            .child(probe)
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .mx(px(side_margin))
                                    .h(px(pill_h))
                                    .rounded(tab_radius)
                                    .when(is_essential, |el| {
                                        el.border(theme.spacing.favorite_active_border_width)
                                            .border_color(pill_border)
                                    })
                                    .bg(pill_bg)
                                    .when(!is_active, |el| {
                                        let border = if is_essential {
                                            theme.spacing.favorite_active_border_width
                                        } else {
                                            px(0.0)
                                        };
                                        el.child(
                                            HoverFill::new(hover, tab_radius)
                                                .border(border, pill_border)
                                                .when_some(close_link, HoverFill::link),
                                        )
                                    })
                                    .flex()
                                    .items_center()
                                    .when(content.centered, Styled::justify_center)
                                    .when(!content.centered, |el| {
                                        el.gap(theme.spacing.tab_icon_gap)
                                            .pl(theme.spacing.tab_padding)
                                            .pr(theme.spacing.tab_padding / 2.0)
                                    })
                                    .text_color(text_color)
                                    .font_family(theme.typography.family.clone())
                                    .text_size(font_size)
                                    .when_some(container_color, |el, color| {
                                        el.child(
                                            ContainerMarker::new(color, Corners::all(tab_radius))
                                                .orientation(
                                                    ContainerMarkerOrientation::Horizontal,
                                                ),
                                        )
                                    })
                                    .children(icon)
                                    .children(reset)
                                    .children(title_elem)
                                    .children(alert_indicator)
                                    .children(close),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                                    let (origin, w, h) = pill_bounds_down.borrow().map_or(
                                        (event.position, width, pill_h),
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
                                            source: DragSource::Tab(id),
                                            pane: None,
                                            label: drag_title.clone(),
                                            favicon: drag_favicon.clone(),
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
                                }),
                            )
                            .on_aux_click(middle_only(cx.listener(
                                move |this, event: &gpui::ClickEvent, _, cx| {
                                    let origin =
                                        crate::session::commands::click_origin(event.modifiers());
                                    let session = this.session.upgrade();
                                    if let Some(session) = session
                                        && session.read(cx).middle_click_sleeps(id)
                                    {
                                        session.update(cx, |session, cx| {
                                            session.middle_click_tab(id, origin, cx);
                                        });
                                    } else {
                                        this.close_tab_from_mouse(id, origin, cx);
                                    }
                                },
                            )))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    if let Some(s) = this.session.upgrade() {
                                        s.update(cx, |s, cx| {
                                            let anchor =
                                                s.surface_point_to_frame(false, event.position);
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
                            .on_hover(move |hovered, _window, cx| {
                                if *hovered {
                                    let Some((dragging, tab_width, update_delay)) = hover_entity
                                        .update(cx, |this, _| {
                                            if this.drag.is_dragging() {
                                                return (true, 0.0, false);
                                            }
                                            let w = this
                                                .last_widths
                                                .active
                                                .max(this.last_widths.inactive);
                                            let changed = (w - this.hover_width).abs() > 0.5;
                                            if changed {
                                                this.hover_width = w;
                                            }
                                            (false, w, changed)
                                        })
                                        .ok()
                                    else {
                                        return;
                                    };
                                    if dragging {
                                        return;
                                    }
                                    let Some(bounds) = *pill_bounds_hover.borrow() else {
                                        return;
                                    };
                                    if let Some(s) = hover_session.upgrade() {
                                        s.update(cx, |s, cx| {
                                            if update_delay {
                                                s.set_tab_preview_delay(
                                                    tab_width,
                                                    TAB_PINNED_WIDTH,
                                                    TAB_STANDARD_WIDTH,
                                                    cx,
                                                );
                                            }
                                            let anchor = s.surface_bounds_to_frame(false, bounds);
                                            s.schedule_tab_preview(id, anchor, true, cx);
                                        });
                                    }
                                } else if let Some(s) = hover_session.upgrade() {
                                    s.update(cx, |s, cx| s.note_tab_preview_exit(id, cx));
                                }
                            })
                            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                                if this.drag.is_dragging() {
                                    return;
                                }
                                if event.click_count() == 2 {
                                    this.request(cx, move |browser, cx| {
                                        browser.request_tab_rename(id, cx);
                                    });
                                    return;
                                }
                                this.request(cx, move |browser, cx| {
                                    browser.activate_tab(id, cx);
                                });
                            }));
                        Some(with_focus(DragSlotKey::Tab(id), tab_row, tab_radius))
                    }
                    DisplayedRow::PinnedHeader
                    | DisplayedRow::TodayHeader
                    | DisplayedRow::NewTabRow => None,
                }
            })
            .collect();

        let surface_rec = Rc::clone(&self.drag.recorder);
        let closing_bounds_probe = Rc::clone(&self.closing_bounds);
        let strip_caption = Rc::clone(&self.caption_controls);
        let strip_session = self.session.clone();
        let drag_active = self.drag.is_active();
        let closing_active = self.closing.is_active();
        let drag_weak = cx.entity().downgrade();
        let move_weak = drag_weak.clone();
        let closing_weak = drag_weak.clone();
        let up_weak = drag_weak;
        let surface_probe = canvas(
            move |bounds, window, _| {
                surface_rec.borrow_mut().surface_bounds = Some(bounds);
                *closing_bounds_probe.borrow_mut() = Some(bounds);
                strip_caption.borrow_mut().begin_strip_pass();
                schedule_caption_publish(&strip_caption, &strip_session, window);
            },
            move |_, (), window, _| {
                if closing_active {
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            drop(closing_weak.update(cx, |this, cx| {
                                this.on_closing_mouse_move(event.position, cx);
                            }));
                        }
                    });
                }
                if !drag_active {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        drop(move_weak.update(cx, |this, cx| {
                            this.on_mouse_move(event, window, cx);
                        }));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        drop(up_weak.update(cx, |this, cx| {
                            this.on_mouse_up(event, window, cx);
                        }));
                    }
                });
            },
        )
        .absolute()
        .inset_0();

        let needs_frame = self.width_motion.is_animating() || self.icon_anims.is_animating();
        let window_id = window.window_handle().window_id();
        if needs_frame && self.animation_scheduled != Some(window_id) {
            self.animation_scheduled = Some(window_id);
            let anim_weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                drop(anim_weak.update(cx, HorizontalTabStrip::tick_animations));
            });
        }

        self.drag
            .tick_ghost_return(theme.animations_enabled(cx), window, cx, |this| {
                &mut this.drag
            });
        let now = Instant::now();
        if self.split.advance(now) | self.drag.is_reshaping(now, &theme) {
            window.request_animation_frame();
        }
        let drag_overlay = if self.drag.shows_ghost() {
            let mut recorder = self.drag.recorder.borrow_mut();
            let origin = recorder
                .surface_bounds
                .map_or_else(GpuiPoint::default, |b| b.origin);
            let slots = recorder.measured_slots(&self.displayed_rows, None);
            render_drag_overlay(&self.drag, slots, origin, (44.0, 44.0), rtl, &theme)
        } else {
            None
        };

        let new_tab_btn =
            render_new_tab_button(&self.session, colors, &theme, &self.caption_controls);

        div()
            .id("horizontal-tab-strip-root")
            .on_key_down(cx.listener(Self::on_strip_key_down))
            .relative()
            .size_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .child(surface_probe)
            .child(
                div()
                    .min_w_0()
                    .max_w(px(tabs_viewport_w))
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .children(strip_elements),
            )
            .child(new_tab_btn)
            .children(drag_overlay)
            .into_any_element()
    }
}

fn assign_group(slots: &mut [StripSlot], begin: usize, end: usize, kind: StripGroup) {
    for (i, slot) in slots
        .iter_mut()
        .enumerate()
        .skip(begin)
        .take(end.saturating_sub(begin))
    {
        *slot = StripSlot {
            group: kind,
            first: i == begin,
            last: i + 1 == end,
        };
    }
}

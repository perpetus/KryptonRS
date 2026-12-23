//! Shared tab, folder, split-pane, and Essentials drag state machine and
//! overlays for both the vertical sidebar and horizontal tab strip
//! (ported from `tab_list_drag.cpp:1-999` and `tab_drag_visuals.cpp:1-245`).
//!
//! No focus is requested, no popup is opened, and no timers run. Escape,
//! window deactivation, missing primary button, capture loss, profile hide, or
//! removal of the dragged item cancels the drag cleanly.

mod motion;
pub(crate) mod scroll_anchor;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, CursorStyle, Pixels, Point as GpuiPoint, RenderImage, Rgba, ScrollHandle,
    SharedString, div, px,
};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::{FolderId, TabId},
    },
    model::{
        folder::{Folder, MAX_FOLDER_DEPTH},
        folder_order::FolderChild,
        multi_page::split::MAX_SPLIT_MEMBERS,
        tab_drop::TabDropSection,
    },
    presentation::{folders::folder_row_inset, multi_page::SplitDrop},
    state::folder_state::FolderState,
};
use kr_ui::{
    Appearance, Icon, IconRole, IconSurface, IconView, Theme, color::mix, tokens::tabs::TAB_DRAG,
};

use crate::sidebar::tab_row::render_site_icon;

/// What kind of item initiated the drag (`tab_list_drag.cpp:151-183`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DragSource {
    Tab(TabId),
    Folder(FolderId),
    Essential(TabId),
}

/// Lifecycle phase of a pointer drag (`tab_list_drag.cpp:128-365`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DragPhase {
    #[default]
    Idle,
    Pressed,
    Dragging,
}

/// Flattened row identity used by drag slot measurement and drop resolution
/// (`tab_list_drag.cpp:588-723`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DisplayedRow {
    Folder {
        id: FolderId,
        depth: usize,
        collapsed: bool,
        parent: Option<FolderId>,
    },
    Tab {
        id: TabId,
        folder: Option<FolderId>,
        depth: usize,
        split_panes: [Option<TabId>; MAX_SPLIT_MEMBERS],
    },
    PinnedHeader,
    TodayHeader,
    NewTabRow,
}

/// Stable identity of the row that published a geometry probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DragSlotKey {
    Tab(TabId),
    Folder(FolderId),
    PinnedHeader,
    TodayHeader,
    NewTabRow,
}

impl DisplayedRow {
    pub(crate) const fn depth(self) -> Option<usize> {
        match self {
            Self::Folder { depth, .. } | Self::Tab { depth, .. } => Some(depth),
            Self::PinnedHeader | Self::TodayHeader | Self::NewTabRow => None,
        }
    }

    pub(crate) const fn slot_key(self) -> DragSlotKey {
        match self {
            Self::Tab { id, .. } => DragSlotKey::Tab(id),
            Self::Folder { id, .. } => DragSlotKey::Folder(id),
            Self::PinnedHeader => DragSlotKey::PinnedHeader,
            Self::TodayHeader => DragSlotKey::TodayHeader,
            Self::NewTabRow => DragSlotKey::NewTabRow,
        }
    }

    #[must_use]
    pub(crate) const fn tab_id(self) -> Option<TabId> {
        match self {
            Self::Tab { id, .. } => Some(id),
            Self::Folder { .. } | Self::PinnedHeader | Self::TodayHeader | Self::NewTabRow => None,
        }
    }

    #[must_use]
    pub(crate) const fn folder_id(self) -> Option<FolderId> {
        match self {
            Self::Folder { id, .. } => Some(id),
            Self::Tab { .. } | Self::PinnedHeader | Self::TodayHeader | Self::NewTabRow => None,
        }
    }
}

/// Measured painted geometry for one visible row or horizontal tab pill
/// (`tab_list_drag.cpp:506-558`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DragSlot {
    pub(crate) key: DragSlotKey,
    pub(crate) index: usize,
    pub(crate) start: f32,
    pub(crate) end: f32,
    pub(crate) bounds: Rect,
    pub(crate) panes: [Option<(TabId, Rect)>; MAX_SPLIT_MEMBERS],
}

/// Shared paint-time slot bounds collector (mutated during paint without
/// calling `cx.notify()` or writing GPUI globals).
#[derive(Default)]
pub(crate) struct DragSlotRecorder {
    pub(crate) surface_bounds: Option<Bounds<Pixels>>,
    pub(crate) list_bounds: Option<Bounds<Pixels>>,
    slots: Vec<DragSlot>,
    measured: Vec<DragSlot>,
}

impl DragSlotRecorder {
    pub(crate) fn slot(&self, index: usize, row: DisplayedRow) -> Option<&DragSlot> {
        let at = self
            .slots
            .binary_search_by_key(&index, |slot| slot.index)
            .ok()?;
        self.slots.get(at).filter(|slot| slot.key == row.slot_key())
    }

    pub(crate) fn retain_below(&mut self, len: usize) {
        self.slots.retain(|slot| slot.index < len);
    }

    pub(crate) fn record_slot(
        &mut self,
        index: usize,
        key: DragSlotKey,
        bounds: Bounds<Pixels>,
        horizontal: bool,
        panes: [Option<(TabId, Rect)>; MAX_SPLIT_MEMBERS],
    ) {
        let rect = gpui_bounds_to_rect(bounds);
        let (start, end) = if horizontal {
            (rect.x, rect.right())
        } else {
            (rect.y, rect.bottom())
        };
        let slot = DragSlot {
            key,
            index,
            start,
            end,
            bounds: rect,
            panes,
        };
        match self.slots.binary_search_by_key(&index, |slot| slot.index) {
            Ok(at) => {
                if let Some(existing) = self.slots.get_mut(at) {
                    *existing = slot;
                }
            }
            Err(at) => self.slots.insert(at, slot),
        }
    }

    /// Resolves geometry in the visible viewport. Tile reuse can move the rows
    /// without running their canvas probes, so the uniform list owns their Y.
    pub(crate) fn measured_slots(
        &mut self,
        rows: &[DisplayedRow],
        scroll: Option<&ScrollHandle>,
    ) -> &[DragSlot] {
        self.measured.clear();
        let still_current = |slot: &DragSlot| {
            rows.get(slot.index)
                .is_some_and(|row| row.slot_key() == slot.key)
        };
        if let Some(scroll) = scroll {
            let first = scroll.top_item();
            let last = scroll.bottom_item();
            let offset = scroll.offset().y;
            let start = self.slots.partition_point(|slot| slot.index < first);
            self.measured.extend(
                self.slots
                    .iter()
                    .skip(start)
                    .take_while(|slot| slot.index <= last)
                    .filter(|slot| still_current(slot))
                    .filter_map(|slot| {
                        let row = scroll.bounds_for_item(slot.index)?;
                        let y = f32::from(row.origin.y + offset);
                        let shift = y - slot.bounds.y;
                        let mut placed = *slot;
                        placed.start += shift;
                        placed.end += shift;
                        placed.bounds.y = y;
                        for (_, pane) in placed.panes.iter_mut().flatten() {
                            pane.y += shift;
                        }
                        Some(placed)
                    }),
            );
        } else {
            self.measured
                .extend(self.slots.iter().copied().filter(still_current));
        }
        // Adjacent visible rows share their gap midpoint
        // (tab_list_drag.cpp:546-557).
        let mut iter = self.measured.iter_mut();
        if let Some(mut previous) = iter.next() {
            for slot in iter {
                if slot.index == previous.index + 1 {
                    let middle = f32::midpoint(previous.end, slot.start);
                    previous.end = middle;
                    slot.start = middle;
                }
                previous = slot;
            }
        }
        &self.measured
    }
}

/// Resolved drop target under the pointer (`tab_list_drag.cpp:280-316`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum DropTarget {
    #[default]
    None,
    Essentials {
        slot: usize,
    },
    List {
        position: usize,
        folder: Option<FolderId>,
        depth: usize,
    },
    Folder {
        folder: FolderId,
    },
    Split {
        pane: TabId,
        bounds: Rect,
    },
    SplitBlocked {
        pane: TabId,
    },
}

impl DropTarget {
    /// Returns the pointer cursor matching WinUI's `SetDragCursor`
    /// (`tab_list_drag.cpp:434-452`).
    #[must_use]
    pub(crate) const fn cursor(self) -> CursorStyle {
        match self {
            Self::Split { .. } => CursorStyle::Crosshair,
            Self::SplitBlocked { .. } => CursorStyle::OperationNotAllowed,
            Self::None | Self::Essentials { .. } | Self::List { .. } | Self::Folder { .. } => {
                CursorStyle::Arrow
            }
        }
    }
}

/// Snapshot captured at drag press so the floating ghost survives row recycling
/// (`tab_drag_visuals.cpp:99-166`).
#[derive(Clone, Debug)]
pub(crate) struct DragPressInfo {
    pub(crate) source: DragSource,
    pub(crate) pane: Option<TabId>,
    pub(crate) label: SharedString,
    pub(crate) favicon: Option<Arc<RenderImage>>,
    pub(crate) origin: GpuiPoint<Pixels>,
    pub(crate) grab: Point,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// One input-transparent ghost layer for this chrome surface.
#[derive(Default)]
struct DragGhostLayer {
    surface: Option<gpui::CompositionSurfaceId>,
    offset: Option<GpuiPoint<Pixels>>,
    failed: bool,
}

impl DragGhostLayer {
    fn move_to<T: 'static>(
        &mut self,
        offset: GpuiPoint<Pixels>,
        window: &gpui::Window,
        cx: &Context<T>,
    ) -> bool {
        if self.failed {
            return false;
        }
        let Some(composition) = window.window_composition() else {
            return false;
        };
        if self.offset == Some(offset) {
            return self.surface.is_some();
        }
        let result = (|| {
            let surface = if let Some(surface) = self.surface {
                surface
            } else {
                let surface = composition.create_gpui_surface(None)?.id();
                self.surface = Some(surface);
                let handle = window.window_handle();
                cx.on_release(move |_, cx| {
                    cx.defer(move |cx| {
                        drop(handle.update(cx, |_, window, _| {
                            if let Some(composition) = window.window_composition() {
                                drop(composition.remove_surface(surface));
                            }
                        }));
                    });
                })
                .detach();
                surface
            };
            composition.set_compositor_offset(surface, offset)
        })();
        if let Err(error) = result {
            self.failed = true;
            self.offset = None;
            if let Some(surface) = self.surface.take() {
                drop(composition.remove_surface(surface));
            }
            report_ghost_fallback(&error);
            return false;
        }
        self.offset = Some(offset);
        true
    }
}

fn report_ghost_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    LOGGED.call_once(|| log::warn!("tabs: using same-scene drag tracking: {error}"));
}

/// Shared tab/folder/split drag controller state for vertical sidebar or
/// horizontal tab strip.
pub(crate) struct TabDragState {
    pub(crate) horizontal: bool,
    pub(crate) phase: DragPhase,
    pub(crate) source: Option<DragSource>,
    pub(crate) pane: Option<TabId>,
    pub(crate) label: SharedString,
    pub(crate) favicon: Option<Arc<RenderImage>>,
    pub(crate) origin: GpuiPoint<Pixels>,
    pub(crate) pointer: GpuiPoint<Pixels>,
    pub(crate) row_grab: Point,
    pub(crate) tile_grab: Point,
    pub(crate) row_width: f32,
    pub(crate) row_height: f32,
    pub(crate) target: DropTarget,
    pub(crate) show_tile: bool,
    ghost: DragGhostLayer,
    ghost_return: Option<motion::GhostReturn>,
    held_for_drop: bool,
    pub(crate) recorder: Rc<RefCell<DragSlotRecorder>>,
}

impl TabDragState {
    #[must_use]
    pub(crate) fn new(horizontal: bool) -> Self {
        let offset = -f32::from(TAB_DRAG.tile_cursor_offset);
        Self {
            horizontal,
            phase: DragPhase::Idle,
            source: None,
            pane: None,
            label: SharedString::default(),
            favicon: None,
            origin: GpuiPoint::default(),
            pointer: GpuiPoint::default(),
            row_grab: Point::default(),
            tile_grab: Point {
                x: offset,
                y: offset,
            },
            row_width: 0.0,
            row_height: 0.0,
            target: DropTarget::None,
            show_tile: false,
            ghost: DragGhostLayer::default(),
            ghost_return: None,
            held_for_drop: false,
            recorder: Rc::new(RefCell::new(DragSlotRecorder::default())),
        }
    }

    #[must_use]
    pub(crate) const fn is_dragging(&self) -> bool {
        matches!(self.phase, DragPhase::Dragging)
    }

    #[must_use]
    pub(crate) const fn is_active(&self) -> bool {
        !matches!(self.phase, DragPhase::Idle)
    }

    #[must_use]
    pub(crate) const fn dragged_tab(&self) -> Option<TabId> {
        match self.source {
            Some(DragSource::Tab(id) | DragSource::Essential(id)) => Some(id),
            Some(DragSource::Folder(_)) | None => None,
        }
    }

    #[must_use]
    pub(crate) const fn highlighted_folder(&self) -> Option<FolderId> {
        match self.target {
            DropTarget::Folder { folder } => Some(folder),
            DropTarget::None
            | DropTarget::Essentials { .. }
            | DropTarget::List { .. }
            | DropTarget::Split { .. }
            | DropTarget::SplitBlocked { .. } => None,
        }
    }

    /// Move the ghost without painting it again when its dimensions and target
    /// stay the same. A missing system layer uses the original scene geometry.
    pub(crate) fn move_ghost<T: 'static>(
        &mut self,
        window: &gpui::Window,
        cx: &Context<T>,
    ) -> bool {
        if !self.is_dragging() {
            return false;
        }
        let grab = if self.show_tile {
            self.tile_grab
        } else {
            self.row_grab
        };
        let origin = self
            .recorder
            .borrow()
            .surface_bounds
            .map(|bounds| bounds.origin);
        let Some(origin) = origin else {
            return false;
        };
        let offset = self.pointer - origin - gpui::point(px(grab.x), px(grab.y));
        self.ghost.move_to(offset, window, cx)
    }

    pub(crate) const fn shows_ghost(&self) -> bool {
        self.is_dragging() || self.held_for_drop || self.ghost_return.is_some()
    }

    pub(crate) fn ghost_row(&self) -> Option<DragSlotKey> {
        if !self.shows_ghost() || self.pane.is_some() {
            return None;
        }
        match self.source {
            Some(DragSource::Tab(id)) => Some(DragSlotKey::Tab(id)),
            Some(DragSource::Folder(id)) => Some(DragSlotKey::Folder(id)),
            Some(DragSource::Essential(_)) | None => None,
        }
    }

    /// The decorative ghost can stay put while a host move is in flight.
    pub(crate) fn hold_ghost_for_drop(&mut self) {
        self.phase = DragPhase::Idle;
        self.target = DropTarget::None;
        self.held_for_drop = true;
    }

    pub(crate) fn release_drop_ghost(&mut self) {
        if self.held_for_drop {
            self.clear();
        }
    }

    /// Arms a potential drag on primary mouse down (`tab_list_drag.cpp:128-199`).
    pub(crate) fn press(&mut self, info: DragPressInfo) {
        if self.phase == DragPhase::Dragging {
            return;
        }
        if self.ghost_return.take().is_some() {
            self.ghost.offset = None;
        }
        let tile_offset = -f32::from(TAB_DRAG.tile_cursor_offset);
        let tile_grab = if matches!(info.source, DragSource::Essential(_)) {
            info.grab
        } else {
            Point {
                x: tile_offset,
                y: tile_offset,
            }
        };
        self.held_for_drop = false;
        self.phase = DragPhase::Pressed;
        self.source = Some(info.source);
        self.pane = info.pane;
        self.label = info.label;
        self.favicon = info.favicon;
        self.origin = info.origin;
        self.pointer = info.origin;
        self.row_grab = info.grab;
        self.tile_grab = tile_grab;
        self.row_width = info.width;
        self.row_height = info.height;
        self.target = DropTarget::None;
        self.show_tile = matches!(info.source, DragSource::Essential(_));
    }

    /// Checks whether pointer motion crossed `SM_CXDRAG` / `SM_CYDRAG`
    /// (`tab_list_drag.cpp:34-42`).
    #[must_use]
    pub(crate) fn past_threshold(
        &self,
        position: GpuiPoint<Pixels>,
        scale: f32,
        threshold_px: (f32, f32),
    ) -> bool {
        let dx = (f32::from(position.x) - f32::from(self.origin.x)).abs() * scale;
        let dy = (f32::from(position.y) - f32::from(self.origin.y)).abs() * scale;
        dx >= threshold_px.0 || dy >= threshold_px.1
    }

    /// Transitions from `Pressed` to `Dragging` (`tab_list_drag.cpp:332-408`).
    pub(crate) fn begin(&mut self, pointer: GpuiPoint<Pixels>) {
        self.phase = DragPhase::Dragging;
        self.pointer = pointer;
        self.target = DropTarget::None;
        self.show_tile = matches!(self.source, Some(DragSource::Essential(_)));
    }

    /// Resets all drag state (`tab_list_drag.cpp:831-885`).
    pub(crate) fn clear(&mut self) {
        self.ghost_return = None;
        self.held_for_drop = false;
        self.phase = DragPhase::Idle;
        self.source = None;
        self.pane = None;
        self.label = SharedString::default();
        self.favicon = None;
        self.target = DropTarget::None;
        self.show_tile = false;
    }
}

/// Computes the vertical autoscroll step in DIPs near the top/bottom edge of
/// the sidebar list (`tab_list_drag.cpp:486-504`).
///
/// Horizontal strips fit their tabs and never autoscroll.
#[must_use]
pub(crate) fn edge_scroll_delta(
    pointer_y: f32,
    list_bounds: Rect,
    edge_zone: f32,
    horizontal: bool,
) -> f32 {
    if horizontal || list_bounds.height <= 0.0 {
        return 0.0;
    }
    let local_y = pointer_y - list_bounds.y;
    let step = f32::from(TAB_DRAG.edge_scroll);
    if local_y < edge_zone {
        -step
    } else if local_y > list_bounds.height - edge_zone {
        step
    } else {
        0.0
    }
}

/// Prevents a folder from being dropped into itself or one of its descendants
/// (`tab_list_drag.cpp:726-740`).
#[must_use]
pub(crate) fn accepts_folder_drop(
    source: DragSource,
    target: FolderId,
    folders: &FolderState,
) -> bool {
    let DragSource::Folder(dragged) = source else {
        return true;
    };
    let mut current = Some(target);
    for _ in 0..=folders.folders().len().min(MAX_FOLDER_DEPTH + 1) {
        let Some(id) = current else {
            break;
        };
        if id == dragged {
            return false;
        }
        current = folders.find(id).and_then(|f| f.parent);
    }
    true
}

/// Resolves a window-space pointer position against the measured row slots
/// (`tab_list_drag.cpp:560-724`).
#[expect(
    clippy::too_many_arguments,
    reason = "Matches TabList::ListTarget inputs across vertical sidebar and horizontal strip"
)]
pub(crate) fn list_target(
    point: Point,
    horizontal: bool,
    icon_only: bool,
    rtl: bool,
    source: DragSource,
    dragged_pane: Option<TabId>,
    rows: &[DisplayedRow],
    slots: &[DragSlot],
    folders: &FolderState,
    split_drop_at: impl Fn(TabId, TabId) -> SplitDrop,
) -> DropTarget {
    let Some(first) = slots.first() else {
        return DropTarget::None;
    };
    let at = if horizontal { point.x } else { point.y };
    let mut hit = None;
    for slot in slots {
        if at < slot.end {
            hit = Some(slot);
            break;
        }
    }
    let (hit, fraction) = if let Some(slot) = hit {
        let frac = ((at - slot.start) / (slot.end - slot.start).max(1.0)).clamp(0.0, 1.0);
        (slot, frac)
    } else {
        (slots.last().unwrap_or(first), 1.0)
    };
    let before = hit.index;
    let after = hit.index + 1;
    let mut position = if fraction < TAB_DRAG.move_threshold {
        before
    } else {
        after
    };

    let Some(&hit_row) = rows.get(hit.index) else {
        return DropTarget::None;
    };

    // Folder drag path (`tab_list_drag.cpp:581-670`).
    if let DragSource::Folder(dragged_folder) = source {
        let end = rows
            .iter()
            .position(|r| matches!(r, DisplayedRow::PinnedHeader))
            .or_else(|| {
                rows.iter()
                    .position(|r| matches!(r, DisplayedRow::TodayHeader))
            });
        let Some(end) = end else {
            return DropTarget::None;
        };
        if horizontal || icon_only || position > end {
            return DropTarget::None;
        }
        let leading = if rtl {
            hit.bounds.right() - point.x
        } else {
            point.x - hit.bounds.x
        };
        let mut parent = None;
        let mut depth = 0_usize;
        match hit_row {
            DisplayedRow::Folder {
                id,
                depth: d,
                collapsed,
                parent: p,
            } => {
                depth = d;
                parent = p;
                if leading >= folder_row_inset(depth)
                    && (TAB_DRAG.folder_threshold..=1.0 - TAB_DRAG.folder_threshold)
                        .contains(&fraction)
                    && accepts_folder_drop(source, id, folders)
                {
                    return DropTarget::Folder { folder: id };
                }
                if position == after
                    && !collapsed
                    && leading >= folder_row_inset(depth + 1)
                    && accepts_folder_drop(source, id, folders)
                {
                    return DropTarget::List {
                        position: after,
                        folder: Some(id),
                        depth: depth + 1,
                    };
                }
            }
            DisplayedRow::Tab {
                folder, depth: d, ..
            } => {
                parent = folder;
                depth = d;
            }
            DisplayedRow::PinnedHeader | DisplayedRow::TodayHeader | DisplayedRow::NewTabRow => {}
        }

        let row_container = |row: DisplayedRow| -> Option<FolderId> {
            match row {
                DisplayedRow::Tab { folder, .. } => folder,
                DisplayedRow::Folder { parent, .. } => parent,
                DisplayedRow::PinnedHeader
                | DisplayedRow::TodayHeader
                | DisplayedRow::NewTabRow => None,
            }
        };

        let after_subtree = |mut i: usize, ancestor: FolderId| -> usize {
            while i < end {
                let Some(&row) = rows.get(i) else {
                    break;
                };
                let mut id = row_container(row);
                for _ in 0..MAX_FOLDER_DEPTH {
                    let Some(cur) = id else {
                        break;
                    };
                    if cur == ancestor {
                        break;
                    }
                    id = folders.find(cur).and_then(|f| f.parent);
                }
                if id != Some(ancestor) {
                    break;
                }
                i += 1;
            }
            i
        };

        let insert_before = position == before;
        if !insert_before && let DisplayedRow::Folder { id, .. } = hit_row {
            position = after_subtree(position, id);
        }

        while let Some(p) = parent {
            if leading >= folder_row_inset(depth) && accepts_folder_drop(source, p, folders) {
                break;
            }
            let Some(ancestor) = folders.find(p) else {
                return DropTarget::None;
            };
            if insert_before {
                if let Some(idx) = rows.iter().position(|r| r.folder_id() == Some(p)) {
                    position = idx;
                }
            } else {
                position = after_subtree(position, p);
            }
            parent = ancestor.parent;
            depth = depth.saturating_sub(1);
        }

        let _ = dragged_folder;
        return DropTarget::List {
            position,
            folder: parent,
            depth,
        };
    }

    // Split middle band check (`tab_list_drag.cpp:671-710`).
    let point_in = |bounds: Rect| {
        point.x >= bounds.x
            && point.x < bounds.right()
            && point.y >= bounds.y
            && point.y < bounds.bottom()
    };
    let dragged_tab = match source {
        DragSource::Tab(id) | DragSource::Essential(id) => dragged_pane.unwrap_or(id),
        DragSource::Folder(_) => return DropTarget::None,
    };
    let band_inset = (1.0 - TAB_DRAG.split_band_fraction) / 2.0;
    if let DisplayedRow::Tab { id: tab, .. } = hit_row
        && point_in(hit.bounds)
    {
        let mut target_pane = Some(tab);
        let mut target_bounds = hit.bounds;
        if hit.panes[0].is_some() {
            target_pane = None;
            for (pane_id, pane_bounds) in hit.panes.into_iter().flatten() {
                if point_in(pane_bounds) {
                    target_pane = Some(pane_id);
                    target_bounds = pane_bounds;
                    break;
                }
            }
        }
        let mut middle = target_bounds;
        if horizontal {
            middle.x += middle.width * band_inset;
            middle.width *= TAB_DRAG.split_band_fraction;
        } else {
            middle.y += middle.height * band_inset;
            middle.height *= TAB_DRAG.split_band_fraction;
        }
        if let Some(target) = target_pane
            && point_in(middle)
        {
            match split_drop_at(dragged_tab, target) {
                SplitDrop::Available => {
                    return DropTarget::Split {
                        pane: target,
                        bounds: target_bounds,
                    };
                }
                SplitDrop::Blocked => {
                    return DropTarget::SplitBlocked { pane: target };
                }
                SplitDrop::Reorder => {}
            }
        }
    }

    // Folder middle drop for a tab (`tab_list_drag.cpp:711-722`).
    if let DisplayedRow::Folder { id, collapsed, .. } = hit_row {
        if fraction < TAB_DRAG.folder_threshold {
            position = before;
        } else if collapsed && fraction > 1.0 - TAB_DRAG.folder_threshold {
            position = after;
        } else if accepts_folder_drop(source, id, folders) {
            return DropTarget::Folder { folder: id };
        }
    }

    // Inside a folder, tabs and subfolders share one order
    // (`kr_core::model::folder_order`), so a line belongs to the row it
    // touches. Above a row it joins that row's folder before the row. Below
    // a tab, or below a collapsed subfolder, it joins that folder after the
    // row. The same height between two levels therefore means different
    // places, and the line's indent shows which.
    if !horizontal && !icon_only {
        let container = if position == before {
            match hit_row {
                DisplayedRow::Folder { parent, depth, .. } => parent.map(|id| (id, depth)),
                DisplayedRow::Tab { folder, depth, .. } => folder.map(|id| (id, depth)),
                DisplayedRow::PinnedHeader
                | DisplayedRow::TodayHeader
                | DisplayedRow::NewTabRow => None,
            }
        } else {
            match hit_row {
                DisplayedRow::Folder {
                    parent,
                    depth,
                    collapsed,
                    ..
                } => parent.filter(|_| collapsed).map(|id| (id, depth)),
                DisplayedRow::Tab { folder, depth, .. } => folder.map(|id| (id, depth)),
                DisplayedRow::PinnedHeader
                | DisplayedRow::TodayHeader
                | DisplayedRow::NewTabRow => None,
            }
        };
        if let Some((folder, depth)) = container {
            return DropTarget::List {
                position,
                folder: Some(folder),
                depth,
            };
        }
    }

    DropTarget::List {
        position,
        folder: None,
        depth: 0,
    }
}

/// Resolves the [`TabDropSection`] for a drop at `position`
/// (`tab_list_drag.cpp:887-913`).
#[must_use]
pub(crate) fn section_at(
    position: usize,
    horizontal: bool,
    essentials_end: usize,
    pinned_end: usize,
    dragged_tab: Option<TabId>,
    rows: &[DisplayedRow],
) -> TabDropSection {
    if horizontal {
        let strip_section = |index: usize| {
            if index < essentials_end {
                TabDropSection::Essentials
            } else if index < pinned_end {
                TabDropSection::Pinned
            } else {
                TabDropSection::Regular
            }
        };
        let after = strip_section(position);
        if position == 0 {
            return after;
        }
        let before = strip_section(position - 1);
        if before == after {
            return before;
        }
        let origin_index =
            dragged_tab.and_then(|id| rows.iter().position(|r| r.tab_id() == Some(id)));
        return if origin_index.is_some_and(|idx| strip_section(idx) == before) {
            before
        } else {
            after
        };
    }

    let today = rows
        .iter()
        .position(|r| matches!(r, DisplayedRow::TodayHeader));
    if today.is_some_and(|idx| position <= idx) {
        TabDropSection::Pinned
    } else {
        TabDropSection::Regular
    }
}

/// Resolves `(previous, next)` neighbour tab IDs inside the drop's section,
/// excluding the dragged tab or using surviving split members when detaching
/// a split pane (`tab_list_drag.cpp:915-975`).
#[must_use]
pub(crate) fn neighbours_at(
    position: usize,
    horizontal: bool,
    essentials_end: usize,
    pinned_end: usize,
    dragged_tab: Option<TabId>,
    dragged_pane: Option<TabId>,
    rows: &[DisplayedRow],
) -> (Option<TabId>, Option<TabId>) {
    let mut begin = 0_usize;
    let mut end = rows.len();

    if horizontal {
        match section_at(
            position,
            true,
            essentials_end,
            pinned_end,
            dragged_tab,
            rows,
        ) {
            TabDropSection::Essentials => end = essentials_end.min(rows.len()),
            TabDropSection::Pinned => {
                begin = essentials_end.min(rows.len());
                end = pinned_end.min(rows.len());
            }
            TabDropSection::Keep | TabDropSection::Regular => {
                begin = pinned_end.min(rows.len());
            }
        }
    } else {
        let today = rows
            .iter()
            .position(|r| matches!(r, DisplayedRow::TodayHeader));
        let pinned = rows
            .iter()
            .position(|r| matches!(r, DisplayedRow::PinnedHeader));
        if let Some(today_idx) = today
            && position > today_idx
        {
            begin = today_idx + 1;
        } else {
            if let Some(today_idx) = today {
                end = today_idx;
            }
            if let Some(pinned_idx) = pinned {
                if position > pinned_idx {
                    begin = pinned_idx + 1;
                } else {
                    end = pinned_idx;
                }
            }
        }
    }

    let neighbour = |index: usize, pick_last: bool| -> Option<TabId> {
        let &DisplayedRow::Tab {
            id, split_panes, ..
        } = rows.get(index)?
        else {
            return None;
        };
        if Some(id) != dragged_tab {
            return Some(id);
        }
        let pane = dragged_pane?;
        let mut survivors = split_panes
            .into_iter()
            .flatten()
            .filter(|&member| member != pane);
        if pick_last {
            survivors.next_back()
        } else {
            survivors.next()
        }
    };

    let mut previous = None;
    let mut i = position.min(end);
    while previous.is_none() && i > begin {
        i -= 1;
        previous = neighbour(i, true);
    }

    let mut next = None;
    let mut j = position.max(begin);
    while next.is_none() && j < end {
        next = neighbour(j, false);
        j += 1;
    }

    (previous, next)
}

/// Counts sibling folders preceding `position` under `parent`
/// (`tab_list_drag.cpp:977-989`).
#[must_use]
pub(crate) fn folder_order_at(
    position: usize,
    parent: Option<FolderId>,
    dragged_folder: FolderId,
    rows: &[DisplayedRow],
    folders: &FolderState,
) -> usize {
    let mut order = 0_usize;
    for &row in rows.iter().take(position.min(rows.len())) {
        if let Some(folder_id) = row.folder_id()
            && folder_id != dragged_folder
            && folders
                .find(folder_id)
                .is_some_and(|f: &Folder| f.parent == parent)
        {
            order += 1;
        }
    }
    order
}

/// The position of a line at `position` among `container`'s subfolders and
/// own tabs (`children`, in display order), not counting the dragged item.
/// The line comes before the first of the container's direct children shown
/// at or after it; rows inside a subfolder are skipped, and leaving the
/// container means the end.
#[must_use]
pub(crate) fn folder_child_index(
    position: usize,
    container: FolderId,
    child_depth: usize,
    dragged: FolderChild,
    rows: &[DisplayedRow],
    children: &[FolderChild],
) -> usize {
    let mut anchor = None;
    for &row in rows.iter().skip(position) {
        let (child, depth, inside) = match row {
            DisplayedRow::Folder {
                id, depth, parent, ..
            } => (FolderChild::Folder(id), depth, parent == Some(container)),
            DisplayedRow::Tab {
                id,
                depth,
                folder,
                split_panes,
                ..
            } => {
                // Dragging a pane leaves the other panes in place. Anchor
                // before the first surviving sibling even when the lifted
                // pane was the displayed representative of the split row.
                let first = split_panes
                    .into_iter()
                    .flatten()
                    .find(|&pane| FolderChild::Tab(pane) != dragged)
                    .unwrap_or(id);
                (FolderChild::Tab(first), depth, folder == Some(container))
            }
            DisplayedRow::PinnedHeader | DisplayedRow::TodayHeader | DisplayedRow::NewTabRow => {
                break;
            }
        };
        if depth > child_depth || child == dragged {
            continue;
        }
        if depth == child_depth && inside {
            anchor = Some(child);
        }
        break;
    }
    let mut remaining = children.iter().filter(|&&child| child != dragged);
    anchor
        .and_then(|anchor| remaining.position(|&child| child == anchor))
        .unwrap_or_else(|| children.iter().filter(|&&child| child != dragged).count())
}

/// Computes the drop indicator / split outline ink (`tab_list_drag.cpp:794-802`).
#[must_use]
pub(crate) fn indicator_color(theme: &Theme) -> Rgba {
    if theme.system.high_contrast {
        return theme.palette.text;
    }
    let target = if matches!(theme.appearance, Appearance::Dark) {
        TAB_DRAG.indicator_dark
    } else {
        TAB_DRAG.indicator_light
    };
    mix(theme.accent, target, TAB_DRAG.indicator_mix)
}

/// Renders the drop indicator line + ring, split outline, and floating drag
/// preview over the surface's client rectangle (`tab_drag_visuals.cpp:33-243`).
pub(crate) fn render_drag_overlay(
    drag: &TabDragState,
    slots: &[DragSlot],
    surface_origin: GpuiPoint<Pixels>,
    tile_size: (f32, f32),
    rtl: bool,
    theme: &Theme,
) -> Option<AnyElement> {
    if !drag.shows_ghost() {
        return None;
    }
    let ox = f32::from(surface_origin.x);
    let oy = f32::from(surface_origin.y);
    let ink = indicator_color(theme);
    let thickness = f32::from(TAB_DRAG.indicator_thickness);
    let separation = f32::from(TAB_DRAG.indicator_separation);
    let gap = f32::from(TAB_DRAG.indicator_gap);
    let line_radius =
        theme.resolve_radius(px(f32::from(TAB_DRAG.indicator_radius).min(thickness / 2.0)));

    let mut overlay_children: Vec<AnyElement> = Vec::with_capacity(3);

    match drag.target {
        DropTarget::List {
            position, depth, ..
        } => {
            let previous = slots.iter().find(|s| s.index + 1 == position);
            let next = slots.iter().find(|s| s.index == position);
            let pad = if drag.horizontal {
                f32::from(theme.spacing.tab_inset)
            } else {
                f32::from(theme.spacing.tab_gap)
            };
            let at_win = match (previous, next) {
                (Some(p), _) => Some(p.end + if next.is_some() { 0.0 } else { pad }),
                (None, Some(n)) => Some(n.start - pad),
                (None, None) => None,
            };
            if let (Some(reference), Some(at_win)) = (previous.or(next), at_win) {
                let mut bounds = Rect {
                    x: reference.bounds.x - ox,
                    y: reference.bounds.y - oy,
                    width: reference.bounds.width,
                    height: reference.bounds.height,
                };
                // Folder reorder indicators follow the destination nesting depth.
                if matches!(drag.source, Some(DragSource::Folder(_))) && depth > 0 {
                    let inset = bounds.width.min(folder_row_inset(depth));
                    if !rtl {
                        bounds.x += inset;
                    }
                    bounds.width -= inset;
                }
                let at = at_win - if drag.horizontal { ox } else { oy };
                let ring_diameter = 4.0 * thickness;
                let ring_offset = 2.0 * thickness;

                if drag.horizontal {
                    // Vertical drop indicator line + top ring (`tab_drag_visuals.cpp:196-199`).
                    let start = bounds.y + separation / 2.0 + 2.0 * thickness + gap;
                    let end = bounds.bottom() - separation / 2.0;
                    let length = (end - start).max(0.0);
                    overlay_children.push(
                        div()
                            .absolute()
                            .left(px(at - thickness / 2.0))
                            .top(px(start))
                            .w(px(thickness))
                            .h(px(length))
                            .rounded(line_radius)
                            .bg(ink)
                            .into_any_element(),
                    );
                    overlay_children.push(
                        div()
                            .absolute()
                            .left(px(at - ring_offset))
                            .top(px(start - thickness - ring_offset))
                            .w(px(ring_diameter))
                            .h(px(ring_diameter))
                            .rounded_full()
                            .border(px(thickness))
                            .border_color(ink)
                            .into_any_element(),
                    );
                } else {
                    // Horizontal drop indicator line + leading ring (`tab_drag_visuals.cpp:200-204`).
                    let at = at.round();
                    let start = bounds.x + separation / 2.0 + 2.0 * thickness + gap;
                    let end = bounds.right() - separation / 2.0;
                    let length = (end - start).max(0.0);
                    overlay_children.push(
                        div()
                            .absolute()
                            .left(px(start))
                            .top(px(at))
                            .w(px(length))
                            .h(px(thickness))
                            .rounded(line_radius)
                            .bg(ink)
                            .into_any_element(),
                    );
                    overlay_children.push(
                        div()
                            .absolute()
                            .left(px(start - thickness - ring_offset))
                            .top(px(at + thickness / 2.0 - ring_offset))
                            .w(px(ring_diameter))
                            .h(px(ring_diameter))
                            .rounded_full()
                            .border(px(thickness))
                            .border_color(ink)
                            .into_any_element(),
                    );
                }
            }
        }
        DropTarget::Split { bounds, .. } => {
            // Split target outline (`tab_drag_visuals.cpp:221-233`).
            let radius = theme.resolve_radius(theme.radii.tab);
            overlay_children.push(
                div()
                    .absolute()
                    .left(px(bounds.x - ox))
                    .top(px(bounds.y - oy))
                    .w(px(bounds.width.max(0.0)))
                    .h(px(bounds.height.max(0.0)))
                    .rounded(radius)
                    .border(px(thickness))
                    .border_color(ink)
                    .into_any_element(),
            );
        }
        DropTarget::None
        | DropTarget::Essentials { .. }
        | DropTarget::Folder { .. }
        | DropTarget::SplitBlocked { .. } => {}
    }

    // Floating ghost preview (`tab_drag_visuals.cpp:79-176`).
    let layer = drag.ghost.surface.filter(|_| drag.ghost.offset.is_some());
    let grab = if drag.show_tile {
        drag.tile_grab
    } else {
        drag.row_grab
    };
    let left = if layer.is_some() {
        0.0
    } else {
        f32::from(drag.pointer.x) - ox - grab.x
    };
    let top = if layer.is_some() {
        0.0
    } else {
        f32::from(drag.pointer.y) - oy - grab.y
    };
    let icon = if matches!(drag.source, Some(DragSource::Folder(_))) {
        IconView::new(Icon::Role(IconRole::Folder))
            .size(theme.spacing.icon_size)
            .color(theme.palette.icon)
            .surface(IconSurface::Chrome)
            .into_any_element()
    } else {
        render_site_icon(
            drag.favicon.clone(),
            theme.palette.icon,
            IconSurface::Chrome,
            theme.spacing.icon_size,
        )
    };

    let ghost = if drag.show_tile {
        let (tw, th) = tile_size;
        let w = if tw > 0.0 { tw } else { th.max(44.0) };
        let h = th.max(32.0);
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded(theme.resolve_radius(theme.radii.favorite))
            .bg(theme.palette.favorite)
            .opacity(TAB_DRAG.ghost_opacity)
            .flex()
            .items_center()
            .justify_center()
            .child(icon)
            .into_any_element()
    } else {
        let w = drag.row_width.max(40.0);
        let h = drag.row_height.max(28.0);
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .px(theme.spacing.tab_padding)
            .rounded(theme.resolve_radius(theme.radii.tab))
            .bg(theme.palette.tab_active)
            .opacity(TAB_DRAG.ghost_opacity)
            .flex()
            .items_center()
            .gap(theme.spacing.tab_icon_gap)
            .overflow_hidden()
            .text_color(theme.palette.text)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(drag.label.clone()),
            )
            .into_any_element()
    };
    overlay_children.push(if let Some(layer) = layer {
        kr_ui::composition_layer::CompositionLayer::new(ghost, layer).into_any_element()
    } else {
        ghost
    });

    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when(drag.is_dragging(), |el| el.cursor(drag.target.cursor()))
            .children(overlay_children)
            .into_any_element(),
    )
}

/// Converts GPUI `Bounds<Pixels>` to `kr_core::core::geometry::Rect` in DIPs.
#[must_use]
pub(crate) fn gpui_bounds_to_rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

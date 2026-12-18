//! Sidebar Essentials grid with drag-gap shifting and reflow layout
//! (ported from `favorites_grid.cpp:116-640`).

use std::{collections::HashMap, time::Instant};

use gpui::Pixels;
use kr_core::{
    core::{geometry::Point, ids::TabId},
    layout::shell_layout::ShellLayout,
    metrics::sidebar as sidebar_metrics,
    presentation::favorite_layout::present_favorite_grid,
};
use kr_ui::{
    Theme,
    tokens::{motion::curves, tabs::TAB_DRAG},
};

/// Active per-tile shift animation during an Essentials drag (`favorites_grid.cpp:536-558`).
#[derive(Clone, Copy, Debug)]
struct TileShiftAnim {
    from_x: f32,
    from_y: f32,
    to_x: f32,
    to_y: f32,
    started_at: Instant,
    duration_secs: f32,
}

impl TileShiftAnim {
    fn sample(&self, now: Instant) -> (f32, f32, bool) {
        if self.duration_secs <= 0.0 {
            return (self.to_x, self.to_y, false);
        }
        let raw = (now.saturating_duration_since(self.started_at).as_secs_f32()
            / self.duration_secs)
            .clamp(0.0, 1.0);
        let eased = curves::TAB_DRAG_SHIFT.evaluate(raw);
        let x = self.from_x + (self.to_x - self.from_x) * eased;
        let y = self.from_y + (self.to_y - self.from_y) * eased;
        (x, y, raw < 1.0)
    }
}

/// Geometry, gap-shifting, and hit-testing state for the sidebar Essentials grid.
///
/// Mirrors `FavoritesGrid` (`favorites_grid.cpp:160-640`). Animations run via
/// `on_next_frame` only while a tile shift is in flight and stop immediately
/// on settle (zero idle CPU).
#[derive(Default)]
pub(crate) struct FavoritesGridState {
    order: Vec<TabId>,
    width: f32,
    columns: usize,
    row_height: f32,
    dragging: bool,
    dragged: Option<TabId>,
    accepts_tabs: bool,
    gap: Option<usize>,
    settling: bool,
    shifts: HashMap<TabId, TileShiftAnim>,
    last_bounds: Option<gpui::Bounds<Pixels>>,
}

impl FavoritesGridState {
    /// Synchronizes current Essential order and layout metrics from `Store`.
    ///
    /// Returns `true` if the dragged Essential disappeared from the model
    /// (`favorites_grid.cpp:405-409`).
    pub(crate) fn sync(
        &mut self,
        favorites: &[TabId],
        layout: &ShellLayout,
        theme: &Theme,
        animate: bool,
    ) -> bool {
        let order_changed = self.order.as_slice() != favorites;
        if order_changed {
            self.order.clear();
            self.order.extend_from_slice(favorites);
            self.shifts.retain(|id, _| self.order.contains(id));
        }

        let cells = self.visible_cell_count();
        let grid = present_favorite_grid(layout, cells);
        self.width = grid.width;
        self.columns = grid.columns.max(1);
        self.row_height = if layout.narrow_sidebar_rail {
            sidebar_metrics::NARROW_RAIL_TILE
        } else {
            f32::from(theme.spacing.favorite_height)
        };

        let dragged_removed = if self.dragging
            && let Some(dragged) = self.dragged
            && !self.order.contains(&dragged)
        {
            self.dragged = None;
            self.gap = None;
            true
        } else {
            false
        };

        if self.settling {
            self.settling = false;
            self.settle(order_changed, theme, animate);
        }

        dragged_removed
    }

    /// Number of grid cells currently laid out (`favorites_grid.cpp:419-426`).
    #[must_use]
    pub(crate) fn visible_cell_count(&self) -> usize {
        let mut cells = self.order.len();
        let show_gap = (self.dragging
            && self.accepts_tabs
            && self.dragged.is_none()
            && (self.gap.is_some() || cells == 0))
            || (self.settling && self.dragged.is_none() && self.gap.is_some());
        if show_gap {
            cells += 1;
        }
        cells
    }

    #[must_use]
    pub(crate) fn is_visible(&self) -> bool {
        self.visible_cell_count() > 0
    }

    #[must_use]
    pub(crate) const fn columns(&self) -> usize {
        if self.columns == 0 { 1 } else { self.columns }
    }

    #[must_use]
    pub(crate) const fn dragging(&self) -> bool {
        self.dragging
    }

    #[must_use]
    pub(crate) const fn dragged(&self) -> Option<TabId> {
        self.dragged
    }

    /// Records the grid's last painted window-space bounds (for drag hit testing).
    pub(crate) fn set_bounds(&mut self, bounds: gpui::Bounds<Pixels>) {
        self.last_bounds = Some(bounds);
    }

    /// Computed cell `(width, height)` in DIPs (`favorites_grid.cpp:462-468`).
    #[must_use]
    pub(crate) fn cell_size(&self, theme: &Theme) -> (f32, f32) {
        let cols = self.columns() as f32;
        let gap: f32 = theme.spacing.favorite_gap.into();
        let width = self
            .last_bounds
            .map_or(self.width, |b| f32::from(b.size.width));
        let cell_w = ((width - gap * (cols - 1.0)) / cols).max(0.0);
        (cell_w, self.row_height)
    }

    /// Cell origin `(x, y)` in grid-local DIPs (`favorites_grid.cpp:470-476`).
    #[must_use]
    pub(crate) fn cell_origin(&self, index: usize, theme: &Theme) -> Point {
        let cols = self.columns();
        let (cell_w, cell_h) = self.cell_size(theme);
        let gap: f32 = theme.spacing.favorite_gap.into();
        Point {
            x: (index % cols) as f32 * (cell_w + gap),
            y: (index / cols) as f32 * (cell_h + gap),
        }
    }

    /// Total grid height in DIPs (`favorites_grid.cpp:427-431`).
    #[must_use]
    pub(crate) fn total_height(&self, theme: &Theme) -> f32 {
        let cells = self.visible_cell_count();
        if cells == 0 {
            return 0.0;
        }
        let cols = self.columns();
        let rows = cells.div_ceil(cols);
        let gap: f32 = theme.spacing.favorite_gap.into();
        rows as f32 * self.row_height + rows.saturating_sub(1) as f32 * gap
    }

    /// Starts a drag session (`favorites_grid.cpp:478-497`).
    ///
    /// Hides the dragged Essential tile (`opacity(0)`) while its floating
    /// preview follows the pointer. Opens a 1-cell drop target when dragging
    /// a regular/pinned tab over an empty Essentials grid.
    pub(crate) fn begin_drag(&mut self, dragged: Option<TabId>, accepts_tabs: bool, theme: &Theme) {
        if self.settling {
            self.settling = false;
            self.settle(true, theme, false);
        }
        self.dragging = true;
        self.dragged = dragged.filter(|id| self.order.contains(id));
        self.accepts_tabs = accepts_tabs;
        self.gap = None;
    }

    /// Maps a window-space pointer position to an Essentials drop slot index
    /// (`favorites_grid.cpp:560-579`).
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "grid coordinates are clamped non-negative before indexing"
    )]
    pub(crate) fn slot_at_window_point(
        &self,
        window_point: gpui::Point<Pixels>,
        theme: &Theme,
    ) -> Option<usize> {
        if !self.dragging || !self.is_visible() {
            return None;
        }
        let bounds = self.last_bounds?;
        let local_x = f32::from(window_point.x - bounds.origin.x);
        let local_y = f32::from(window_point.y - bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        if local_x < 0.0 || local_y < 0.0 || local_x >= width || local_y >= height {
            return None;
        }
        let (cell_w, cell_h) = self.cell_size(theme);
        let gap: f32 = theme.spacing.favorite_gap.into();
        let cols = self.columns();
        let stride_x = (cell_w + gap).max(1.0);
        let stride_y = (cell_h + gap).max(1.0);
        let col = ((local_x.max(0.0) / stride_x) as usize).min(cols.saturating_sub(1));
        let row = (local_y.max(0.0) / stride_y) as usize;
        // A moved Essential lands among the others; an added tab among all of them.
        let last = if self.dragged.is_some() {
            self.order.len().saturating_sub(1)
        } else {
            self.order.len()
        };
        Some((row * cols + col).min(last))
    }

    /// Returns `(previous, next)` Essential neighbours at `slot`, excluding the
    /// dragged Essential (`favorites_grid.cpp:581-596`).
    #[must_use]
    pub(crate) fn neighbours(&self, slot: usize) -> (Option<TabId>, Option<TabId>) {
        let mut previous = None;
        let mut next = None;
        let mut rank = 0_usize;
        for &id in &self.order {
            if Some(id) == self.dragged {
                continue;
            }
            if rank + 1 == slot {
                previous = Some(id);
            }
            if rank == slot {
                next = Some(id);
                break;
            }
            rank += 1;
        }
        (previous, next)
    }

    /// Updates the hovered drop gap and shifts sibling tiles with
    /// `TAB_DRAG.shift_ms` / `TAB_DRAG_SHIFT` (`favorites_grid.cpp:598-618`).
    pub(crate) fn show_gap(&mut self, slot: Option<usize>, theme: &Theme, animate: bool) {
        if !self.dragging || self.gap == slot {
            return;
        }
        self.gap = slot;
        let now = Instant::now();
        let from = self
            .dragged
            .and_then(|id| self.order.iter().position(|&t| t == id))
            .unwrap_or(self.order.len());
        let duration_secs = if animate {
            theme.duration(TAB_DRAG.shift_ms).as_secs_f32()
        } else {
            0.0
        };

        for (index, &id) in self.order.iter().enumerate() {
            if Some(id) == self.dragged {
                continue;
            }
            let destination = if let Some(target_slot) = slot {
                let rank = if index > from { index - 1 } else { index };
                if rank >= target_slot { rank + 1 } else { rank }
            } else {
                index
            };
            let at = self.cell_origin(index, theme);
            let to = self.cell_origin(destination, theme);
            let target_dx = to.x - at.x;
            let target_dy = to.y - at.y;
            let (cur_x, cur_y) = self.current_offset(id, now);
            if (cur_x - target_dx).abs() < 0.01 && (cur_y - target_dy).abs() < 0.01 {
                if target_dx == 0.0 && target_dy == 0.0 {
                    self.shifts.remove(&id);
                }
                continue;
            }
            self.shifts.insert(
                id,
                TileShiftAnim {
                    from_x: cur_x,
                    from_y: cur_y,
                    to_x: target_dx,
                    to_y: target_dy,
                    started_at: now,
                    duration_secs,
                },
            );
        }
    }

    /// Ends the drag session (`favorites_grid.cpp:620-630`).
    pub(crate) fn end_drag(&mut self, dropped: bool, theme: &Theme, animate: bool) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        self.accepts_tabs = false;
        if dropped && self.gap.is_some() {
            self.settling = true;
            return;
        }
        self.settle(false, theme, animate);
    }

    /// Settles tile shifts back to resting cells (`favorites_grid.cpp:632-640`).
    fn settle(&mut self, snap: bool, theme: &Theme, animate: bool) {
        self.gap = None;
        self.dragged = None;
        if snap || !animate {
            self.shifts.clear();
            return;
        }
        let now = Instant::now();
        let duration_secs = theme.duration(TAB_DRAG.shift_ms).as_secs_f32();
        let ids: Vec<TabId> = self.shifts.keys().copied().collect();
        for id in ids {
            let (cur_x, cur_y) = self.current_offset(id, now);
            if cur_x.abs() < 0.01 && cur_y.abs() < 0.01 {
                self.shifts.remove(&id);
            } else {
                self.shifts.insert(
                    id,
                    TileShiftAnim {
                        from_x: cur_x,
                        from_y: cur_y,
                        to_x: 0.0,
                        to_y: 0.0,
                        started_at: now,
                        duration_secs,
                    },
                );
            }
        }
    }

    /// Returns the tile's current animated `(dx, dy)` offset and whether any
    /// tile shift animation is still running (stops at `t == 1.0`, zero idle CPU).
    pub(crate) fn sample_offset(&self, id: TabId, now: Instant) -> (f32, f32, bool) {
        self.shifts
            .get(&id)
            .map_or((0.0, 0.0, false), |anim| anim.sample(now))
    }

    /// Cleans up completed zero-offset shift animations after settling.
    pub(crate) fn prune_settled(&mut self, now: Instant) {
        self.shifts.retain(|_, anim| {
            let (x, y, running) = anim.sample(now);
            running || x.abs() >= 0.01 || y.abs() >= 0.01
        });
    }

    fn current_offset(&self, id: TabId, now: Instant) -> (f32, f32) {
        self.shifts.get(&id).map_or((0.0, 0.0), |anim| {
            let (x, y, _) = anim.sample(now);
            (x, y)
        })
    }
}

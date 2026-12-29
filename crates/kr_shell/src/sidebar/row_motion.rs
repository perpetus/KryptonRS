//! Visible-row FLIP for authoritative sidebar publications and drag shifts.

use std::time::{Duration, Instant};

use gpui::{Bounds, Edges, Pixels, Point, ScrollHandle, SubtreeTransform, point, px};
use kr_core::{core::ids::TabId, state::store::Store};
use kr_ui::{
    Theme,
    tokens::motion::{
        SIDEBAR_DRAG_SETTLE_MS, SIDEBAR_DRAG_SHIFT_MS, SIDEBAR_DROP_PUBLICATION_MS,
        SIDEBAR_FOLDER_CLOSE_MS, SIDEBAR_FOLDER_OPEN_MS, SIDEBAR_PIN_MS, SIDEBAR_ROW_INSERT_MS,
        SIDEBAR_ROW_INSERT_OFFSET, SIDEBAR_ROW_REMOVE_MS, SIDEBAR_ROW_REORDER_MS, curves,
    },
};

use super::{
    drop_publication::Destination,
    row_exit::{ExitRow, RowExits},
    row_faces::StillDivider,
    space_slide::{LeavingRow, StillRow},
    tab_drag::{DisplayedRow, DragSlotKey, TabDragState},
};

#[derive(Clone, Copy)]
pub(super) struct Placement {
    index: usize,
    row: DisplayedRow,
    pinned: bool,
    pub(super) origin: Point<Pixels>,
    pub(super) opacity: f32,
    pub(super) clip_bottom: Pixels,
}

impl Placement {
    pub(super) fn key(self) -> DragSlotKey {
        self.row.slot_key()
    }
}

#[derive(Clone, Copy)]
pub(super) enum Timing {
    Drag,
    Drop,
    Insert,
    Remove,
    Pin,
    Reorder,
    FolderOpen,
    FolderClose,
}

impl Timing {
    pub(super) fn duration(self, theme: &Theme) -> Duration {
        theme.duration(match self {
            Self::Drag => SIDEBAR_DRAG_SHIFT_MS,
            Self::Drop => SIDEBAR_DRAG_SETTLE_MS,
            Self::Insert => SIDEBAR_ROW_INSERT_MS,
            Self::Remove => SIDEBAR_ROW_REMOVE_MS,
            Self::Pin => SIDEBAR_PIN_MS,
            Self::Reorder => SIDEBAR_ROW_REORDER_MS,
            Self::FolderOpen => SIDEBAR_FOLDER_OPEN_MS,
            Self::FolderClose => SIDEBAR_FOLDER_CLOSE_MS,
        })
    }

    pub(super) fn fraction(self, start: Instant, now: Instant, theme: &Theme) -> f32 {
        let elapsed = now.saturating_duration_since(start);
        let duration = self.duration(theme);
        if elapsed >= duration {
            1.0
        } else {
            self.ease(elapsed.as_secs_f32() / duration.as_secs_f32())
        }
    }

    fn ease(self, t: f32) -> f32 {
        match self {
            Self::Drag => curves::SIDEBAR_DRAG_SHIFT,
            Self::Drop => curves::SIDEBAR_DRAG_SETTLE,
            Self::Pin => curves::SIDEBAR_PIN,
            Self::FolderOpen | Self::FolderClose => curves::FOLDER_MOTION,
            Self::Insert | Self::Remove | Self::Reorder => curves::TAB_DRAG_SHIFT,
        }
        .evaluate(t)
    }
}

#[derive(Clone, Copy)]
struct RowTransition {
    key: DragSlotKey,
    from: Point<Pixels>,
    to: Point<Pixels>,
    opacity: f32,
    target_opacity: f32,
    start: Instant,
    duration: Duration,
    timing: Timing,
    clip: Option<RevealClip>,
    from_clip: Option<Pixels>,
}

#[derive(Clone, Copy)]
struct RevealClip {
    preceding: Pixels,
    total: Pixels,
    row_height: Pixels,
}

impl RevealClip {
    fn sample(self, fraction: f32) -> Edges<Pixels> {
        let visible = (self.total * fraction - self.preceding).clamp(Pixels::ZERO, self.row_height);
        Edges {
            bottom: self.row_height - visible,
            ..Edges::default()
        }
    }
}

impl RowTransition {
    fn sample(self, now: Instant) -> SubtreeTransform {
        let elapsed = now.saturating_duration_since(self.start);
        let fraction = if elapsed >= self.duration {
            1.0
        } else {
            self.timing
                .ease(elapsed.as_secs_f32() / self.duration.as_secs_f32())
        };
        SubtreeTransform {
            offset: self.from + (self.to - self.from) * fraction,
            opacity: self.opacity + (self.target_opacity - self.opacity) * fraction,
            clip_insets: self.from_clip.map_or_else(
                || self.clip.map(|clip| clip.sample(fraction)),
                |bottom| {
                    Some(Edges {
                        bottom: bottom * (1.0 - fraction),
                        ..Edges::default()
                    })
                },
            ),
            ..SubtreeTransform::default()
        }
    }
}

/// Rows that left the list for the pointer, or came back to it.
#[derive(Clone, Copy)]
pub(super) struct Relisted {
    /// Their index, in the list that has them.
    pub(super) at: usize,
    pub(super) count: usize,
    pub(super) returned: bool,
    /// How far the shorter list scrolled down to stay filled.
    pub(super) slid: Pixels,
}

impl Relisted {
    /// Where a row that wasn't in view comes from, and its opacity there.
    fn entrance(self, index: usize, height: Pixels) -> (Pixels, f32) {
        let extent = height * self.count;
        if index < self.at {
            (-self.slid, 1.0)
        } else if !self.returned {
            (extent - self.slid, 1.0)
        } else if index < self.at + self.count {
            (Pixels::ZERO, 0.0)
        } else {
            (-extent, 1.0)
        }
    }
}

struct DropPublication {
    generation: u64,
    expires: Instant,
    destination: Destination,
    ghost_origin: Point<Pixels>,
}

pub(super) enum DropUpdate {
    Unresolved,
    Resolved,
    Essential(TabId, Point<Pixels>),
}

#[derive(Default)]
pub(super) struct RowMotion {
    active: Vec<RowTransition>,
    next: Vec<RowTransition>,
    before: Vec<Placement>,
    dropped: Vec<Placement>,
    pending: Option<DropPublication>,
    pub(super) exits: RowExits,
    exit_view: Option<ExitViewport>,
    scale: f32,
    generation: u64,
}

impl RowMotion {
    pub(super) const fn waiting_for_drop(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn supersede_drop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
        self.dropped.clear();
    }

    pub(super) fn stop(&mut self) {
        self.supersede_drop();
        self.active.clear();
        self.exits.clear();
        self.exit_view = None;
    }

    pub(super) fn sample(&self, key: DragSlotKey, now: Instant) -> Option<SubtreeTransform> {
        self.active
            .iter()
            .find(|motion| motion.key == key)
            .map(|motion| motion.sample(now))
    }

    pub(super) fn advance(
        &mut self,
        now: Instant,
        theme: &Theme,
        scroll: &ScrollHandle,
        scale: f32,
    ) -> bool {
        if self.exit_view == Some(ExitViewport::new(scroll, scale)) {
            self.exits.rows.retain(|row| row.active(now, theme));
        } else {
            self.exits.rows.clear();
        }
        self.scale = scale;
        if let Some(geometry) = ListGeometry::new(scroll) {
            self.exits.trim(geometry.range());
        }

        self.active.retain(|motion| {
            self.pending.is_some()
                || motion.to != Point::default()
                || now.saturating_duration_since(motion.start) < motion.duration
        });
        !self.exits.rows.is_empty()
            || self
                .active
                .iter()
                .any(|motion| now.saturating_duration_since(motion.start) < motion.duration)
    }

    pub(super) fn before_publication(
        &mut self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        now: Instant,
    ) {
        capture(&mut self.before, &self.active, rows, scroll, now);
    }

    /// Hands over the rows as they were before this publication, placed from the
    /// list's origin. The motion has to stop after it.
    pub(super) fn take_shown(
        &mut self,
        list: Point<Pixels>,
        divider: StillDivider,
    ) -> Vec<LeavingRow> {
        let exits = &mut self.exits;
        self.before
            .drain(..)
            .filter_map(|old| {
                let still = match old.key() {
                    key @ (DragSlotKey::Tab(_) | DragSlotKey::Folder(_)) => {
                        exits.take_still(key)?
                    }
                    DragSlotKey::PinnedHeader => StillRow::PinnedHeading,
                    DragSlotKey::TodayHeader => StillRow::Divider(divider),
                    DragSlotKey::NewTabRow => StillRow::NewTab,
                };
                Some(LeavingRow {
                    still,
                    origin: old.origin - list,
                    opacity: old.opacity,
                })
            })
            .collect()
    }

    pub(super) fn promoted_tab(
        &self,
        store: &Store,
        width: Pixels,
        height: Pixels,
    ) -> Option<(TabId, Bounds<Pixels>)> {
        self.before.iter().find_map(|old| {
            let DragSlotKey::Tab(id) = old.key() else {
                return None;
            };
            let tab = store.tabs().find(id)?;
            tab.flags
                .has(kr_core::model::tabs::TabFlag::Favorite)
                .then_some((id, Bounds::new(old.origin, gpui::size(width, height))))
        })
    }

    pub(super) fn relinquish_tab(&mut self, id: TabId) {
        let key = DragSlotKey::Tab(id);
        self.active.retain(|motion| motion.key != key);
        self.exits.rows.retain(|exit| exit.first.key() != key);
    }

    pub(super) fn await_drop(
        &mut self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        drag: &TabDragState,
        destination: Destination,
        theme: &Theme,
        now: Instant,
    ) -> Option<(u64, Duration)> {
        self.supersede_drop();
        let lifetime = theme.duration(SIDEBAR_DROP_PUBLICATION_MS);
        if lifetime.is_zero() {
            return None;
        }
        capture(&mut self.dropped, &self.active, rows, scroll, now);
        self.pending = Some(DropPublication {
            generation: self.generation,
            expires: now + lifetime,
            destination,
            ghost_origin: drag.ghost_origin(),
        });
        for transition in &mut self.active {
            let pose = transition.sample(now);
            transition.from = pose.offset;
            transition.to = pose.offset;
            transition.opacity = pose.opacity;
            transition.target_opacity = pose.opacity;
            if let Some(clip) = pose.clip_insets {
                transition.clip = Some(RevealClip {
                    preceding: Pixels::ZERO,
                    total: Pixels::ZERO,
                    row_height: clip.bottom,
                });
                transition.from_clip = None;
            }
            transition.start = now;
            transition.duration = Duration::ZERO;
        }
        Some((self.generation, lifetime))
    }

    pub(super) fn timeout(&mut self, generation: u64) -> bool {
        if self
            .pending
            .as_ref()
            .is_none_or(|drop| drop.generation != generation)
        {
            return false;
        }
        self.supersede_drop();
        true
    }

    /// Whether the browser made the move that a drop asked for.
    pub(super) fn landed(&self, store: &Store, now: Instant) -> bool {
        self.accepted(store, now).is_some()
    }

    fn accepted(&self, store: &Store, now: Instant) -> Option<&DropPublication> {
        self.pending.as_ref().filter(|drop| {
            drop.expires > now
                && drop.generation == self.generation
                && drop.destination.matches(store)
        })
    }

    pub(super) fn publish(
        &mut self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        store: &Store,
        theme: &Theme,
        now: Instant,
    ) -> DropUpdate {
        let accepted = self
            .accepted(store, now)
            .map(|drop| (drop.destination, drop.ghost_origin));
        let joined = accepted.and_then(|(destination, _)| destination.joined());
        let removed = self
            .pending
            .as_ref()
            .is_some_and(|drop| !drop.destination.exists(store));
        let Some(geometry) = ListGeometry::new(scroll) else {
            self.stop();
            return DropUpdate::Resolved;
        };
        let mut visible = geometry.visible(rows);
        let unchanged = self
            .before
            .iter()
            .all(|old| visible.next() == Some((old.index, &old.row)))
            && visible.next().is_none();
        if accepted.is_none() && !removed && unchanged {
            return DropUpdate::Unresolved;
        }
        let folder = self.before.iter().find_map(|old| {
            let DisplayedRow::Folder { id, collapsed, .. } = old.row else {
                return None;
            };
            let (
                index,
                DisplayedRow::Folder {
                    collapsed: current,
                    depth,
                    ..
                },
            ) = find(rows, DragSlotKey::Folder(id))?
            else {
                return None;
            };
            if collapsed == current {
                return None;
            }
            if current {
                return Some((Timing::FolderClose, None));
            }
            let first_child = index + 1;
            let child_count = rows
                .iter()
                .skip(first_child)
                .take_while(|child| child.depth().is_some_and(|child_depth| child_depth > depth))
                .count();
            Some((
                Timing::FolderOpen,
                Some(first_child..first_child + child_count),
            ))
        });
        let folder_timing = folder.as_ref().map(|(timing, _)| *timing);
        let previous = if accepted.is_some() {
            &self.dropped
        } else {
            &self.before
        };
        let boundary = pinned_boundary(rows);
        self.next.clear();
        for (index, &row) in geometry.visible(rows) {
            let key = row.slot_key();
            let last = geometry.origin(index);
            let reversed = self
                .exits
                .rows
                .iter()
                .find(|exit| exit.first.key() == key)
                .map(|exit| exit.sample(now, theme));
            let dropped = accepted.filter(|(destination, _)| destination.key() == Some(key));
            // The split's row stays where the tab that took the drop was.
            let joined = joined.filter(|tab| shows(row, *tab));
            let (from, opacity, timing, clip) = if let Some((_, origin)) = dropped {
                (origin - last, 1.0, Timing::Drop, None)
            } else if let Some(exit) = reversed {
                (exit.origin - last, exit.opacity, Timing::FolderOpen, None)
            } else if let Some(first) = previous
                .iter()
                .find(|old| joined.map_or_else(|| old.key() == key, |tab| shows(old.row, tab)))
            {
                let timing = if accepted.is_some() {
                    Timing::Drop
                } else if matches!(key, DragSlotKey::Tab(_)) && first.pinned != (index < boundary) {
                    Timing::Pin
                } else {
                    folder_timing.unwrap_or(Timing::Reorder)
                };
                (first.origin - last, first.opacity, timing, None)
            } else if accepted.is_none()
                && matches!(key, DragSlotKey::Tab(_) | DragSlotKey::Folder(_))
            {
                let group = folder
                    .as_ref()
                    .and_then(|(_, group)| group.as_ref())
                    .filter(|range| range.contains(&index));
                let clip = RevealClip {
                    preceding: group.map_or(Pixels::ZERO, |range| {
                        geometry.height * (index - range.start)
                    }),
                    total: geometry.height * group.map_or(1, ExactSizeIterator::len),
                    row_height: geometry.height,
                };
                (
                    point(Pixels::ZERO, px(SIDEBAR_ROW_INSERT_OFFSET)),
                    0.0,
                    if group.is_some() {
                        Timing::FolderOpen
                    } else {
                        Timing::Insert
                    },
                    Some(clip),
                )
            } else {
                continue;
            };
            let from_clip = reversed.map(|pose| pose.clip_bottom);
            if from != Point::default() || opacity < 1.0 || from_clip.is_some() {
                self.next.push(RowTransition {
                    key,
                    from,
                    to: Point::default(),
                    opacity,
                    target_opacity: 1.0,
                    start: now,
                    duration: timing.duration(theme),
                    timing,
                    clip,
                    from_clip,
                });
            }
        }
        std::mem::swap(&mut self.active, &mut self.next);
        self.update_exits(rows, scroll, now, folder_timing, geometry.height, joined);
        if accepted.is_some() || removed {
            self.supersede_drop();
        }
        if let Some((tab, origin)) = accepted
            .and_then(|(destination, origin)| destination.essential().map(|tab| (tab, origin)))
        {
            DropUpdate::Essential(tab, origin)
        } else if accepted.is_some() || removed {
            DropUpdate::Resolved
        } else {
            DropUpdate::Unresolved
        }
    }

    fn update_exits(
        &mut self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        now: Instant,
        folder_timing: Option<Timing>,
        height: Pixels,
        joined: Option<TabId>,
    ) {
        let viewport = ExitViewport::new(scroll, self.scale);
        if self.exit_view != Some(viewport) {
            self.exits.rows.clear();
        }
        self.exits
            .rows
            .retain(|exit| find(rows, exit.first.key()).is_none());

        let mut disappearing = self
            .before
            .iter()
            .copied()
            .filter(|old| {
                matches!(old.key(), DragSlotKey::Tab(_) | DragSlotKey::Folder(_))
                    && find(rows, old.key()).is_none()
                    && self
                        .pending
                        .as_ref()
                        .is_none_or(|drop| drop.destination.key() != Some(old.key()))
                    && !joined.is_some_and(|tab| shows(old.row, tab))
            })
            .peekable();

        while let Some(first) = disappearing.next() {
            let timing = if matches!(folder_timing, Some(Timing::FolderClose)) {
                Timing::FolderClose
            } else {
                Timing::Remove
            };
            let start = self.exits.rows.len();
            self.exits.rows.push(ExitRow {
                first,
                height,
                start: now,
                timing,
                preceding: Pixels::ZERO,
                total: height,
            });
            if matches!(timing, Timing::FolderClose) {
                let mut next = first.index + 1;
                while let Some(child) = disappearing.next_if(|child| child.index == next) {
                    self.exits.rows.push(ExitRow {
                        first: child,
                        height,
                        start: now,
                        timing,
                        preceding: height * (next - first.index),
                        total: height,
                    });
                    next += 1;
                }
                let total = height * (next - first.index);
                for exit in self.exits.rows.iter_mut().skip(start) {
                    exit.total = total;
                }
            }
        }
        self.exit_view = Some(viewport);
    }

    /// Moves the rows around those that left the list for the pointer, or came
    /// back to it. `before_publication` saw where the rows were.
    pub(super) fn regroup(
        &mut self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        change: Relisted,
        theme: &Theme,
        now: Instant,
    ) {
        let Some(geometry) = ListGeometry::new(scroll) else {
            self.stop();
            return;
        };
        let duration = Timing::Drag.duration(theme);
        self.next.clear();
        for (index, &row) in geometry.visible(rows) {
            let key = row.slot_key();
            let (from, opacity) = self.before.iter().find(|old| old.key() == key).map_or_else(
                || {
                    let (y, opacity) = change.entrance(index, geometry.height);
                    (point(Pixels::ZERO, y), opacity)
                },
                |old| (old.origin - geometry.origin(index), old.opacity),
            );
            if from != Point::default() || opacity < 1.0 {
                self.next.push(RowTransition {
                    key,
                    from,
                    to: Point::default(),
                    opacity,
                    target_opacity: 1.0,
                    start: now,
                    duration,
                    timing: Timing::Drag,
                    clip: None,
                    from_clip: None,
                });
            }
        }
        std::mem::swap(&mut self.active, &mut self.next);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct ExitViewport {
    bounds: Bounds<Pixels>,
    scroll: Point<Pixels>,
    scale: f32,
}

impl ExitViewport {
    fn new(scroll: &ScrollHandle, scale: f32) -> Self {
        Self {
            bounds: scroll.bounds(),
            scroll: scroll.offset(),
            scale,
        }
    }
}

struct ListGeometry {
    first: Point<Pixels>,
    height: Pixels,
    scroll: Point<Pixels>,
    viewport_height: Pixels,
}

impl ListGeometry {
    fn new(scroll: &ScrollHandle) -> Option<Self> {
        let first = scroll.bounds_for_item(0)?;
        let bounds = scroll.bounds();
        let height = first.size.height;
        (height > Pixels::ZERO && bounds.size.height > Pixels::ZERO).then_some(Self {
            first: first.origin,
            height,
            scroll: scroll.offset(),
            viewport_height: bounds.size.height,
        })
    }

    fn origin(&self, index: usize) -> Point<Pixels> {
        self.first + self.scroll + point(Pixels::ZERO, self.height * index)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "visible indices are clamped before converting logical positions"
    )]
    fn range(&self) -> std::ops::Range<usize> {
        let height = f32::from(self.height);
        let top = (-f32::from(self.scroll.y) / height).max(0.0).floor() as usize;
        let count = (f32::from(self.viewport_height) / height).ceil() as usize + 1;
        top..top.saturating_add(count)
    }

    fn visible<'a>(
        &self,
        rows: &'a [DisplayedRow],
    ) -> impl Iterator<Item = (usize, &'a DisplayedRow)> {
        let range = self.range();
        rows.iter().enumerate().skip(range.start).take(range.len())
    }
}

fn capture(
    out: &mut Vec<Placement>,
    active: &[RowTransition],
    rows: &[DisplayedRow],
    scroll: &ScrollHandle,
    now: Instant,
) {
    out.clear();
    let Some(geometry) = ListGeometry::new(scroll) else {
        return;
    };
    let boundary = pinned_boundary(rows);
    out.extend(geometry.visible(rows).map(|(index, &row)| {
        let pose = active
            .iter()
            .find(|motion| motion.key == row.slot_key())
            .map_or_else(SubtreeTransform::default, |motion| motion.sample(now));
        Placement {
            index,
            row,
            pinned: index < boundary,
            origin: geometry.origin(index) + pose.offset,
            opacity: pose.opacity,
            clip_bottom: pose.clip_insets.map_or(Pixels::ZERO, |clip| clip.bottom),
        }
    }));
}

fn find(rows: &[DisplayedRow], key: DragSlotKey) -> Option<(usize, DisplayedRow)> {
    rows.iter()
        .copied()
        .enumerate()
        .find(|(_, row)| row.slot_key() == key)
}

fn pinned_boundary(rows: &[DisplayedRow]) -> usize {
    rows.iter()
        .position(|row| matches!(row, DisplayedRow::TodayHeader))
        .unwrap_or_default()
}

/// Whether `tab` is in this row, by itself or in its split.
fn shows(row: DisplayedRow, tab: TabId) -> bool {
    matches!(row, DisplayedRow::Tab { id, split_panes, .. }
        if id == tab || split_panes.contains(&Some(tab)))
}

/// Where a row is in the window, whether or not the list shows it.
pub(super) fn row_origin(
    rows: &[DisplayedRow],
    key: DragSlotKey,
    scroll: &ScrollHandle,
) -> Option<Point<Pixels>> {
    let (index, _) = find(rows, key)?;
    Some(ListGeometry::new(scroll)?.origin(index))
}

/// Keeps a list of `rows` filled after some left it. Returns how far its rows
/// moved down.
pub(super) fn keep_filled(rows: usize, scroll: &ScrollHandle) -> Pixels {
    let Some(geometry) = ListGeometry::new(scroll) else {
        return Pixels::ZERO;
    };
    let furthest = (geometry.height * rows - geometry.viewport_height).max(Pixels::ZERO);
    let offset = scroll.offset();
    let filled = offset.y.max(-furthest);
    if filled != offset.y {
        scroll.set_offset(point(offset.x, filled));
    }
    filled - offset.y
}

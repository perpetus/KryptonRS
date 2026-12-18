//! Extension drag reordering for the toolbar and address-field strips
//! (`extension_reorder.hpp`).
//!
//! A left press on an extension records it, and nothing else changes, so an
//! ordinary click or context menu keeps its routing. Past the system drag
//! threshold the tile lifts and follows the pointer while its siblings shift
//! to their preview slots. A release on another slot asks the browser to move
//! the extension. The visuals rebase when the browser publishes that order and
//! cancel otherwise.
//!
//! Drop slots come from the unshifted bounds measured at the press, so the
//! retained preview moves only visuals. Shifts are sampled per frame only
//! while one is in flight; a settled strip requests no frames.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, WeakEntity, Window,
};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::ActionId,
    },
    presentation::extension_reorder::{
        ExtensionDrop, ExtensionTile, extension_drag_threshold, extension_slot,
    },
};
use kr_ui::{
    ActiveTheme as _,
    tokens::{motion::curves, tabs::ESSENTIALS_GRID},
};

use crate::ShellSession;

const ORIGIN: Point = Point { x: 0.0, y: 0.0 };

/// One tile's visual offset, eased from `from` to `to` over `duration`
/// seconds (`ExtensionReorder::Shift`, `essentials_grid.reflow_*`).
#[derive(Clone, Copy, Debug)]
struct Shift {
    from: Point,
    to: Point,
    started: Option<Instant>,
    duration: f32,
}

impl Default for Shift {
    fn default() -> Self {
        Self::fixed(ORIGIN)
    }
}

impl Shift {
    const fn fixed(at: Point) -> Self {
        Self {
            from: at,
            to: at,
            started: None,
            duration: 0.0,
        }
    }

    fn at(self, now: Instant) -> (Point, bool) {
        let Some(started) = self.started else {
            return (self.to, false);
        };
        if self.duration <= 0.0 {
            return (self.to, false);
        }
        let raw =
            (now.saturating_duration_since(started).as_secs_f32() / self.duration).clamp(0.0, 1.0);
        let eased = curves::ESSENTIALS_REFLOW.evaluate(raw);
        let point = Point {
            x: (self.to.x - self.from.x).mul_add(eased, self.from.x),
            y: (self.to.y - self.from.y).mul_add(eased, self.from.y),
        };
        (point, raw < 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Tile {
    id: ActionId,
    /// The last painted bounds without the visual offset.
    layout: Rect,
    shift: Shift,
}

#[derive(Default)]
struct State {
    tiles: Vec<Tile>,
    scratch: Vec<ActionId>,
    measured: Vec<ExtensionTile>,
    source: Option<usize>,
    origin: Point,
    dragging: bool,
    suppress_click: bool,
    target: Option<usize>,
    pending: Option<ExtensionDrop>,
    /// When the dropped tile's settle animation ends (`FinishDropPreview`).
    commit_end: Option<Instant>,
    generation: u64,
    /// Motion settings read at the last pointer event; a publication rebases
    /// with them.
    animate: bool,
    duration: f32,
}

/// What one tile draws this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TileVisual {
    pub offset: (f32, f32),
    pub lifted: bool,
    pub dragging: bool,
    pub animating: bool,
}

/// How the current motion settings shape a shift.
#[derive(Clone, Copy, Debug)]
struct Motion {
    animate: bool,
    duration: f32,
    now: Instant,
}

impl Motion {
    fn of(cx: &App) -> Self {
        let theme = cx.theme();
        Self {
            animate: theme.animations_enabled(cx),
            duration: theme.duration(ESSENTIALS_GRID.reflow_ms).as_secs_f32(),
            now: Instant::now(),
        }
    }

    /// Reads the settings and records them for later publications.
    fn note(state: &mut State, cx: &App) -> Self {
        let motion = Self::of(cx);
        state.animate = motion.animate;
        state.duration = motion.duration;
        motion
    }
}

/// Retained drag state for one strip's reorderable extension tiles.
pub(crate) struct ExtensionReorder {
    pinned: bool,
    state: RefCell<State>,
}

impl Default for ExtensionReorder {
    fn default() -> Self {
        Self::new(true)
    }
}

fn to_rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

fn to_point(point: gpui::Point<Pixels>) -> Point {
    Point {
        x: f32::from(point.x),
        y: f32::from(point.y),
    }
}

fn shift_to(tile: &mut Tile, to: Point, motion: Motion) {
    if !motion.animate {
        tile.shift = Shift::fixed(to);
        return;
    }
    if tile.shift.to == to {
        return;
    }
    let (current, _) = tile.shift.at(motion.now);
    tile.shift = Shift {
        from: current,
        to,
        started: Some(motion.now),
        duration: motion.duration,
    };
}

impl State {
    /// `ExtensionReorder::Cancel`: every visual returns to its slot.
    fn cancel(&mut self, motion: Motion) {
        self.generation = self.generation.wrapping_add(1);
        self.commit_end = None;
        self.pending = None;
        self.target = None;
        self.dragging = false;
        self.source = None;
        for tile in &mut self.tiles {
            shift_to(tile, ORIGIN, motion);
        }
    }

    fn active(&self) -> bool {
        self.source.is_some() || self.pending.is_some()
    }

    /// Siblings move to their preview slots; the source keeps following.
    fn set_target(&mut self, from: usize, target: Option<usize>, position: Point, motion: Motion) {
        if self.target == target {
            return;
        }
        self.target = target;
        let drop = target.and_then(|_| ExtensionDrop::at(&self.measured, from, position));
        for (index, tile) in self.tiles.iter_mut().enumerate() {
            if index == from {
                continue;
            }
            let to = drop
                .and_then(|drop| drop.offset_for(&self.measured, index))
                .unwrap_or(ORIGIN);
            shift_to(tile, to, motion);
        }
    }

    /// `RebasePreview`: the browser published the predicted order, so each
    /// tile's offset drops by the slot change and eases back to zero.
    fn rebase(&mut self, drop: ExtensionDrop, motion: Motion) {
        self.pending = None;
        self.commit_end = None;
        for (index, tile) in self.tiles.iter_mut().enumerate() {
            let change = drop.offset_for(&self.measured, index).unwrap_or(ORIGIN);
            let (current, _) = tile.shift.at(motion.now);
            let start = Point {
                x: current.x - change.x,
                y: current.y - change.y,
            };
            tile.shift = Shift::fixed(start);
            shift_to(tile, ORIGIN, motion);
        }
    }
}

impl ExtensionReorder {
    pub(crate) fn new(pinned: bool) -> Self {
        Self {
            pinned,
            state: RefCell::new(State::default()),
        }
    }

    /// `SetTiles`: the rendered reorderable tiles, in published order. Called
    /// once per render before the tiles draw.
    pub(crate) fn set_tiles(&self, ids: impl IntoIterator<Item = ActionId>) {
        let state = &mut *self.state.borrow_mut();
        let motion = Motion {
            animate: state.animate,
            duration: state.duration,
            now: Instant::now(),
        };
        if let Some(end) = state.commit_end
            && motion.now >= end
        {
            // The dropped tile settled before the browser published the move.
            state.commit_end = None;
            if state.pending.is_some() {
                state.cancel(motion);
            }
        }
        state.scratch.clear();
        state.scratch.extend(ids);
        if state.tiles.len() == state.scratch.len()
            && state
                .tiles
                .iter()
                .zip(&state.scratch)
                .all(|(tile, id)| tile.id == *id)
        {
            return;
        }
        match state.pending {
            Some(drop) if drop.matches_publication(&state.measured, &state.scratch) => {
                state.rebase(drop, motion);
            }
            _ => state.cancel(Motion {
                animate: false,
                ..motion
            }),
        }
        let previous = std::mem::take(&mut state.tiles);
        state.tiles.extend(state.scratch.iter().map(|&id| {
            previous
                .iter()
                .find(|tile| tile.id == id)
                .copied()
                .unwrap_or_else(|| Tile {
                    id,
                    layout: Rect::default(),
                    shift: Shift::default(),
                })
        }));
    }

    /// What `id` draws now. Requests another frame while it moves.
    pub(crate) fn visual(&self, id: ActionId) -> TileVisual {
        let state = self.state.borrow();
        let Some((index, tile)) = state
            .tiles
            .iter()
            .enumerate()
            .find(|(_, tile)| tile.id == id)
        else {
            return TileVisual::default();
        };
        let (offset, animating) = tile.shift.at(Instant::now());
        TileVisual {
            offset: (offset.x, offset.y),
            lifted: state.dragging && state.source == Some(index),
            dragging: state.dragging,
            animating: animating || state.commit_end.is_some(),
        }
    }

    /// `ExtensionReorder::Cancel`: immediately clears any active drag and
    /// snaps visuals back to their slots without animation (used on popup close).
    pub(crate) fn cancel_now(&self) {
        let mut state = self.state.borrow_mut();
        state.cancel(Motion {
            animate: false,
            duration: 0.0,
            now: Instant::now(),
        });
    }

    /// A drag ended on this tile, so its click must not run.
    pub(crate) fn suppresses_click(&self) -> bool {
        self.state.borrow().suppress_click
    }

    /// Whether `id` is the strip's first tile, which registers the strip's
    /// pointer listeners each frame.
    pub(crate) fn is_first(&self, id: ActionId) -> bool {
        self.state
            .borrow()
            .tiles
            .first()
            .is_some_and(|tile| tile.id == id)
    }

    /// Records `id`'s painted bounds without its visual offset. A tile that
    /// moved under an active gesture (resize, relayout) cancels it, as the
    /// strip's `SizeChanged` does.
    pub(crate) fn note_bounds(&self, id: ActionId, bounds: Bounds<Pixels>, offset: (f32, f32)) {
        let mut layout = to_rect(bounds);
        layout.x -= offset.0;
        layout.y -= offset.1;
        let state = &mut *self.state.borrow_mut();
        let Some((index, tile)) = state
            .tiles
            .iter_mut()
            .enumerate()
            .find(|(_, tile)| tile.id == id)
        else {
            return;
        };
        tile.layout = layout;
        let moved = state.measured.get(index).is_some_and(|tile| {
            tile.id == id
                && ((tile.bounds.x - layout.x).abs() > 1.0
                    || (tile.bounds.y - layout.y).abs() > 1.0
                    || (tile.bounds.width - layout.width).abs() > 1.0
                    || (tile.bounds.height - layout.height).abs() > 1.0)
        });
        if moved && state.active() {
            state.cancel(Motion {
                animate: false,
                duration: 0.0,
                now: Instant::now(),
            });
        }
    }

    /// `Press`: a left press inside the strip records its tile.
    fn press(&self, position: Point, cx: &App) {
        let state = &mut *self.state.borrow_mut();
        let inside = state
            .tiles
            .iter()
            .any(|tile| tile.layout.contains(position));
        if !inside {
            return;
        }
        let motion = Motion::note(state, cx);
        state.cancel(Motion {
            animate: false,
            ..motion
        });
        state.suppress_click = false;
        if state.tiles.len() < 2 {
            return;
        }
        state.measured.clear();
        state
            .measured
            .extend(state.tiles.iter().map(|tile| ExtensionTile {
                id: tile.id,
                bounds: tile.layout,
            }));
        state.origin = position;
        state.source = extension_slot(&state.measured, position);
    }

    /// `Move`: past the threshold the tile lifts, then follows the pointer.
    /// Returns whether the strip must redraw.
    fn moved(&self, position: Point, left: bool, window: &Window, cx: &App) -> bool {
        let state = &mut *self.state.borrow_mut();
        let Some(from) = state.source else {
            return false;
        };
        let motion = Motion::note(state, cx);
        if !left {
            state.cancel(motion);
            return true;
        }
        if !state.dragging {
            let (x, y) = crate::session::drag_threshold_px(cx);
            if !extension_drag_threshold(
                state.origin,
                position,
                window.scale_factor(),
                Point { x, y },
            ) {
                return false;
            }
            state.dragging = true;
            state.suppress_click = true;
        }
        let follow = Point {
            x: position.x - state.origin.x,
            y: position.y - state.origin.y,
        };
        if let Some(tile) = state.tiles.get_mut(from) {
            tile.shift = Shift::fixed(follow);
        }
        let hit = extension_slot(&state.measured, position).filter(|&hit| hit != from);
        state.set_target(from, hit, position, motion);
        true
    }

    /// `Release`: a drop on another slot asks the browser to move the
    /// extension and settles the tile into its preview slot.
    fn release(&self, position: Point, cx: &App) -> Option<(ActionId, usize, u64, bool)> {
        let state = &mut *self.state.borrow_mut();
        let from = state.source?;
        let motion = Motion::note(state, cx);
        let drop = state
            .dragging
            .then(|| ExtensionDrop::at(&state.measured, from, position))
            .flatten();
        let Some(drop) = drop else {
            state.cancel(motion);
            return None;
        };
        state.set_target(from, Some(drop.to()), position, motion);
        state.pending = Some(drop);
        state.dragging = false;
        state.source = None;
        let target = drop.offset_for(&state.measured, from).unwrap_or(ORIGIN);
        if let Some(tile) = state.tiles.get_mut(from) {
            if motion.animate && tile.shift.to != target {
                shift_to(tile, target, motion);
                state.commit_end =
                    Some(motion.now + std::time::Duration::from_secs_f32(motion.duration));
            } else {
                tile.shift = Shift::fixed(target);
            }
        }
        let action = drop.action(&state.measured)?;
        Some((action, drop.to(), state.generation, motion.animate))
    }

    /// Cancels a drop the browser never published (`Release`'s low-priority
    /// fallback), unless a newer gesture replaced it.
    fn expire(&self, generation: u64) -> bool {
        let state = &mut *self.state.borrow_mut();
        if state.generation != generation || state.pending.is_none() {
            return false;
        }
        state.cancel(Motion {
            animate: false,
            duration: 0.0,
            now: Instant::now(),
        });
        true
    }

    fn cancel_on_lost_capture(&self, cx: &App) -> bool {
        let state = &mut *self.state.borrow_mut();
        if state.source.is_none() {
            return false;
        }
        let motion = Motion::note(state, cx);
        state.cancel(motion);
        true
    }

    /// Registers the strip's pointer listeners for this frame and shows the
    /// move cursor while a tile is lifted. Called from the first tile's paint.
    pub(crate) fn paint(self: &Rc<Self>, session: &WeakEntity<ShellSession>, window: &mut Window) {
        if self.state.borrow().dragging {
            window.set_window_cursor_style(CursorStyle::ClosedHand);
        }
        let reorder = Rc::clone(self);
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                reorder.press(to_point(event.position), cx);
            }
        });
        let reorder = Rc::clone(self);
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && reorder.moved(
                    to_point(event.position),
                    event.pressed_button == Some(MouseButton::Left),
                    window,
                    cx,
                )
            {
                window.refresh();
            }
        });
        let reorder = Rc::clone(self);
        window.on_mouse_event(move |event: &MouseExitEvent, phase, window, cx| {
            // GPUI has no capture-lost event; a lost capture shows up as an
            // exit or a move without the button held.
            if phase == DispatchPhase::Capture
                && event.pressed_button != Some(MouseButton::Left)
                && reorder.cancel_on_lost_capture(cx)
            {
                window.refresh();
            }
        });
        let reorder = Rc::clone(self);
        let session = session.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let released = reorder.release(to_point(event.position), cx);
            window.refresh();
            let Some((action, to, generation, animate)) = released else {
                return;
            };
            if let Some(session) = session.upgrade() {
                let browser = Rc::clone(session.read(cx).browser());
                let pinned = reorder.pinned;
                cx.defer(move |cx| browser.move_extension_action(action, pinned, to, cx));
            }
            if !animate {
                // Let the host's publication and the coalesced render run
                // first, as the dispatcher's low priority does.
                let reorder = Rc::clone(&reorder);
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |window, _| {
                        if reorder.expire(generation) {
                            window.refresh();
                        }
                    });
                });
            }
        });
    }
}

//! Sidebar two-finger workspace swipe gesture & smooth slide settle
//! (ported from `workspace_gesture.cpp:1-142` and `sidebar_chrome.cpp:317-324`).
//!
//! Uses `kr_core::state::store::Store::workspace_swipe` (`WorkspaceSwipeState`
//! axis latching, dominance, lock and activation distances) driven from GPUI's
//! precise touchpad `ScrollEvent`s, with a bounded ease-out slide feedback that
//! stops immediately at rest (zero idle CPU).
//!
//! The swipe is over as soon as the fingers lift. The scroll itself goes on
//! coasting for up to a few seconds after that, which moves nothing here.

use std::time::{Duration, Instant};

use gpui::{ScrollDelta, ScrollEvent, ScrollSource, TouchPhase};
use kr_core::model::workspace_swipe::{WorkspaceSwipeInput, WorkspaceSwipePhase};
use kr_core::state::store::WorkspaceSwipe;
use kr_ui::{Theme, tokens::motion::curves};

/// Maximum visual sidebar slide offset in DIPs while tracking a swipe.
const MAX_VISUAL_SLIDE_DIP: f32 = 42.0;
/// Finger travel in DIPs that brings the strip to its furthest offset.
const FULL_SLIDE_TRAVEL_DIP: f32 = 72.0;

/// Ease-out snap-back duration in milliseconds after a swipe ends or switches.
pub(crate) const SNAP_BACK_MS: f32 = 160.0;

/// How far ahead a lift looks, so a short quick flick counts as a full swipe.
const FLICK_SECS: f32 = 0.12;
/// Time constant of the finger's smoothed speed.
const SPEED_SMOOTHING_SECS: f32 = 0.03;
/// Fingers that rested this long before they lifted don't flick.
const FLICK_REST: Duration = Duration::from_millis(80);

/// Smooth snap-back animation for the sidebar swipe translation.
#[derive(Clone, Copy, Debug)]
struct SlideSnapAnim {
    from_x: f32,
    started_at: Instant,
    duration_secs: f32,
}

impl SlideSnapAnim {
    fn sample(&self, now: Instant) -> (f32, bool) {
        if self.duration_secs <= 0.0 {
            return (0.0, false);
        }
        let raw = (now.saturating_duration_since(self.started_at).as_secs_f32()
            / self.duration_secs)
            .clamp(0.0, 1.0);
        let eased = curves::TAB_DRAG_SHIFT.evaluate(raw);
        (self.from_x * (1.0 - eased), raw < 1.0)
    }
}

/// Sideways speed of the fingers in DIPs per second.
#[derive(Clone, Copy, Debug, Default)]
struct FingerSpeed {
    value: f32,
    moved_at: Option<Instant>,
}

impl FingerSpeed {
    fn moved(&mut self, step: f32, now: Instant) {
        if let Some(last) = self.moved_at {
            let elapsed = now.saturating_duration_since(last).as_secs_f32().max(0.001);
            let weight = 1.0 - (-elapsed / SPEED_SMOOTHING_SECS).exp();
            self.value += (step / elapsed - self.value) * weight;
        }
        self.moved_at = Some(now);
    }

    /// Where fingers lifting at `now` would have carried on to.
    fn ahead(self, now: Instant) -> f32 {
        let resting = self
            .moved_at
            .is_none_or(|last| now.saturating_duration_since(last) >= FLICK_REST);
        if resting {
            0.0
        } else {
            self.value * FLICK_SECS
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Gesture {
    /// Nothing to follow, including what is left of a swipe that ended.
    #[default]
    Idle,
    Tracking,
    /// It switched the Space and only waits for the lift.
    Switched,
}

/// Tracks cumulative touchpad deltas for one workspace swipe gesture and
/// drives smooth visual horizontal slide + snap-back.
#[derive(Default)]
pub(crate) struct WorkspaceSwipeController {
    gesture: Gesture,
    /// The gesture moves the Library panel, so the strip stays in place.
    holds_panel: bool,
    cumulative_x: f32,
    cumulative_y: f32,
    speed: FingerSpeed,
    visual_offset_x: f32,
    snap: Option<SlideSnapAnim>,
    add_progress: Option<f32>,
    add_snap: Option<SlideSnapAnim>,
}

impl WorkspaceSwipeController {
    /// Returns whether the event's modifier/button state allows a workspace
    /// swipe (`workspace_gesture.cpp:92-100`).
    #[must_use]
    pub(crate) fn event_allowed(event: &ScrollEvent) -> bool {
        !event.modifiers.control
            && !event.modifiers.shift
            && !event.modifiers.alt
            && !event.modifiers.platform
    }

    /// Translates one GPUI `ScrollEvent` into a sequence of
    /// [`WorkspaceSwipeInput`] samples to feed into
    /// `ShellSession::handle_workspace_swipe`. Only a touchpad swipes
    /// (`workspace_gesture.cpp:71-73`), so wheel steps pass by.
    pub(crate) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        enabled: bool,
        animate: bool,
        theme: &Theme,
    ) -> [Option<WorkspaceSwipeInput>; 3] {
        if !enabled || !Self::event_allowed(event) {
            return [self.cancel(animate, theme), None, None];
        }
        let ScrollDelta::Pixels(delta) = event.delta else {
            return [None; 3];
        };
        let now = Instant::now();
        // Natural horizontal touchpad scroll moves content in the direction of
        // the finger; invert sign so swiping right->left advances `Next` just
        // like `InteractionTracker` (`workspace_gesture.cpp:123`).
        let step_x = -f32::from(delta.x);
        let step_y = -f32::from(delta.y);

        match event.touch_phase {
            // A gesture that never heard its end is over by now.
            TouchPhase::Started => {
                let stale = self.cancel(false, theme);
                self.start();
                self.follow(step_x, step_y, now);
                let begin = WorkspaceSwipeInput {
                    phase: WorkspaceSwipePhase::Begin,
                    horizontal: 0.0,
                    vertical: 0.0,
                };
                let moved = step_x != 0.0 || step_y != 0.0;
                [stale, Some(begin), moved.then(|| self.update())]
            }
            TouchPhase::Moved if event.source == ScrollSource::Momentum => {
                [self.lift(now, animate, theme), None, None]
            }
            TouchPhase::Moved if self.gesture == Gesture::Tracking => {
                self.follow(step_x, step_y, now);
                [Some(self.update()), None, None]
            }
            TouchPhase::Moved => [None; 3],
            TouchPhase::Ended => [self.lift(now, animate, theme), None, None],
            TouchPhase::Cancelled => [self.cancel(animate, theme), None, None],
        }
    }

    fn start(&mut self) {
        self.snap = None;
        self.gesture = Gesture::Tracking;
        self.holds_panel = false;
        self.cumulative_x = 0.0;
        self.cumulative_y = 0.0;
        self.visual_offset_x = 0.0;
        self.speed = FingerSpeed::default();
    }

    fn follow(&mut self, step_x: f32, step_y: f32, now: Instant) {
        self.cumulative_x += step_x;
        self.cumulative_y += step_y;
        self.speed.moved(step_x, now);
        // Damped rubber-band slide offset while dragging horizontally.
        if self.cumulative_x.abs() > self.cumulative_y.abs() * 1.2 {
            let ratio = (-self.cumulative_x / FULL_SLIDE_TRAVEL_DIP).clamp(-1.0, 1.0);
            self.visual_offset_x = ratio * MAX_VISUAL_SLIDE_DIP;
        }
    }

    const fn update(&self) -> WorkspaceSwipeInput {
        WorkspaceSwipeInput {
            phase: WorkspaceSwipePhase::Update,
            horizontal: self.cumulative_x,
            vertical: self.cumulative_y,
        }
    }

    /// Ends the gesture as the fingers leave the touchpad.
    fn lift(&mut self, now: Instant, animate: bool, theme: &Theme) -> Option<WorkspaceSwipeInput> {
        let gesture = std::mem::take(&mut self.gesture);
        // Adding a Space asks for the full distance, so a flick can't do it.
        let ahead = if self.add_progress.is_some() {
            0.0
        } else {
            self.speed.ahead(now)
        };
        let end = WorkspaceSwipeInput {
            phase: WorkspaceSwipePhase::End,
            horizontal: self.cumulative_x + ahead,
            vertical: self.cumulative_y,
        };
        match gesture {
            Gesture::Idle => return None,
            Gesture::Tracking => self.start_snap(animate, theme),
            // The strip has been on its way back since the switch.
            Gesture::Switched => {}
        }
        Some(end)
    }

    /// Cancels an active gesture (`workspace_gesture.cpp:134-140`). What is left
    /// of it is ignored.
    pub(crate) fn cancel(&mut self, animate: bool, theme: &Theme) -> Option<WorkspaceSwipeInput> {
        match std::mem::take(&mut self.gesture) {
            Gesture::Idle => return None,
            Gesture::Tracking => self.start_snap(animate, theme),
            Gesture::Switched => {}
        }
        Some(WorkspaceSwipeInput {
            phase: WorkspaceSwipePhase::Cancel,
            horizontal: 0.0,
            vertical: 0.0,
        })
    }

    /// Takes in what the shell made of the last input.
    pub(crate) fn apply(
        &mut self,
        swipe: &WorkspaceSwipe,
        holds_panel: bool,
        animate: bool,
        theme: &Theme,
    ) {
        self.update_add(swipe.add_progress, swipe.create, animate, theme);
        self.holds_panel = holds_panel;
        if holds_panel {
            self.snap = None;
            self.visual_offset_x = 0.0;
        }
        // The Space has changed, so the strip returns without waiting for a lift.
        if swipe.switch_to.is_some() && self.gesture == Gesture::Tracking {
            self.gesture = Gesture::Switched;
            self.start_snap(animate, theme);
        }
    }

    /// Whether the strip or the add badge is away from its place.
    pub(crate) const fn displaced(&self) -> bool {
        self.visual_offset_x != 0.0 || self.add_progress.is_some() || self.add_snap.is_some()
    }

    /// The strip offset while a gesture is tracking, `None` otherwise.
    pub(crate) const fn tracking_offset(&self) -> Option<f32> {
        if matches!(self.gesture, Gesture::Tracking)
            && self.add_progress.is_none()
            && !self.holds_panel
        {
            Some(self.visual_offset_x)
        } else {
            None
        }
    }

    fn update_add(&mut self, progress: Option<f32>, accepted: bool, animate: bool, theme: &Theme) {
        if let Some(progress) = progress {
            self.add_progress = Some(progress);
            self.add_snap = None;
        } else if let Some(progress) = self.add_progress.take() {
            self.snap = None;
            self.visual_offset_x = 0.0;
            self.add_snap = (animate && !accepted).then(|| SlideSnapAnim {
                from_x: progress,
                started_at: Instant::now(),
                duration_secs: theme.duration(SNAP_BACK_MS).as_secs_f32(),
            });
        }
    }

    pub(crate) fn sample_add(&mut self, now: Instant) -> (Option<f32>, bool) {
        if let Some(snap) = self.add_snap {
            let (progress, running) = snap.sample(now);
            if !running {
                self.add_snap = None;
            }
            return (running.then_some(progress), running);
        }
        (self.add_progress, false)
    }

    /// Returns `(visual_offset_x, animating)` for rendering the sidebar slide.
    /// Stops immediately when `animating == false` (zero idle CPU).
    pub(crate) fn sample_offset(&mut self, now: Instant) -> (f32, bool) {
        if self.gesture == Gesture::Tracking {
            return (self.visual_offset_x, false);
        }
        if let Some(snap) = self.snap {
            let (offset, running) = snap.sample(now);
            self.visual_offset_x = offset;
            if !running {
                self.snap = None;
                self.visual_offset_x = 0.0;
            }
            return (self.visual_offset_x, running);
        }
        (0.0, false)
    }

    fn start_snap(&mut self, animate: bool, theme: &Theme) {
        if self.visual_offset_x.abs() < 0.5 || !animate {
            self.visual_offset_x = 0.0;
            self.snap = None;
            return;
        }
        self.snap = Some(SlideSnapAnim {
            from_x: self.visual_offset_x,
            started_at: Instant::now(),
            duration_secs: theme.duration(SNAP_BACK_MS).as_secs_f32(),
        });
    }
}

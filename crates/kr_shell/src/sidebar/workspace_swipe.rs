//! Sidebar two-finger workspace swipe gesture & smooth slide settle
//! (ported from `workspace_gesture.cpp:1-142` and `sidebar_chrome.cpp:317-324`).
//!
//! Uses `kr_core::state::store::Store::workspace_swipe` (`WorkspaceSwipeState`
//! axis latching, dominance `1.5`, lock `12` DIP, activation `72` DIP) driven
//! from GPUI's `ScrollEvent` precise touchpad and wheel deltas, with a
//! bounded ease-out slide feedback that stops immediately at rest (zero idle CPU).

use std::time::Instant;

use gpui::{ScrollDelta, ScrollEvent, TouchPhase};
use kr_core::model::workspace_swipe::{WorkspaceSwipeInput, WorkspaceSwipePhase};
use kr_ui::{Theme, tokens::motion::curves};

/// Maximum visual sidebar slide offset in DIPs while tracking a swipe.
const MAX_VISUAL_SLIDE_DIP: f32 = 42.0;

/// Ease-out snap-back duration in milliseconds after a swipe ends or switches.
pub(crate) const SNAP_BACK_MS: f32 = 160.0;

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

/// Tracks cumulative touchpad/wheel deltas for one workspace swipe gesture and
/// drives smooth visual horizontal slide + snap-back.
#[derive(Default)]
pub(crate) struct WorkspaceSwipeController {
    tracking: bool,
    cumulative_x: f32,
    cumulative_y: f32,
    visual_offset_x: f32,
    snap: Option<SlideSnapAnim>,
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
    /// `ShellSession::handle_workspace_swipe`.
    ///
    /// Returns `(inputs_to_dispatch, snap_needed)`.
    pub(crate) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        line_height: f32,
        viewport: (f32, f32),
        enabled: bool,
        animate: bool,
        theme: &Theme,
    ) -> [Option<WorkspaceSwipeInput>; 3] {
        if !enabled || !Self::event_allowed(event) {
            let cancel = self.cancel(animate, theme);
            return [cancel, None, None];
        }

        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(l) => (l.x * line_height, l.y * line_height),
            ScrollDelta::Pages(p) => (p.x * viewport.0, p.y * viewport.1),
        };
        // Natural horizontal touchpad scroll moves content in the direction of
        // the finger; invert sign so swiping right->left advances `Next` just
        // like `InteractionTracker` (`workspace_gesture.cpp:123`).
        let step_x = -dx;
        let step_y = -dy;

        match event.touch_phase {
            TouchPhase::Started => {
                self.snap = None;
                self.tracking = true;
                self.cumulative_x = step_x;
                self.cumulative_y = step_y;
                self.visual_offset_x = 0.0;
                let begin = Some(WorkspaceSwipeInput {
                    phase: WorkspaceSwipePhase::Begin,
                    horizontal: 0.0,
                    vertical: 0.0,
                });
                let update = (step_x != 0.0 || step_y != 0.0).then_some(WorkspaceSwipeInput {
                    phase: WorkspaceSwipePhase::Update,
                    horizontal: self.cumulative_x,
                    vertical: self.cumulative_y,
                });
                [begin, update, None]
            }
            TouchPhase::Moved => {
                let begin = if self.tracking {
                    None
                } else {
                    self.snap = None;
                    self.tracking = true;
                    self.cumulative_x = 0.0;
                    self.cumulative_y = 0.0;
                    Some(WorkspaceSwipeInput {
                        phase: WorkspaceSwipePhase::Begin,
                        horizontal: 0.0,
                        vertical: 0.0,
                    })
                };
                self.cumulative_x += step_x;
                self.cumulative_y += step_y;
                // Damped rubber-band slide offset while dragging horizontally.
                let horizontal_dominant = self.cumulative_x.abs() > self.cumulative_y.abs() * 1.2;
                if horizontal_dominant {
                    let ratio = (-self.cumulative_x / 72.0).clamp(-1.0, 1.0);
                    self.visual_offset_x = ratio * MAX_VISUAL_SLIDE_DIP;
                }
                let update = Some(WorkspaceSwipeInput {
                    phase: WorkspaceSwipePhase::Update,
                    horizontal: self.cumulative_x,
                    vertical: self.cumulative_y,
                });
                [begin, update, None]
            }
            TouchPhase::Ended => {
                if !self.tracking {
                    return [None, None, None];
                }
                self.tracking = false;
                self.start_snap(animate, theme);
                [
                    Some(WorkspaceSwipeInput {
                        phase: WorkspaceSwipePhase::End,
                        horizontal: self.cumulative_x,
                        vertical: self.cumulative_y,
                    }),
                    None,
                    None,
                ]
            }
            TouchPhase::Cancelled => {
                let cancel = self.cancel(animate, theme);
                [cancel, None, None]
            }
        }
    }

    /// Cancels an active gesture (`workspace_gesture.cpp:134-140`).
    pub(crate) fn cancel(&mut self, animate: bool, theme: &Theme) -> Option<WorkspaceSwipeInput> {
        if !self.tracking {
            return None;
        }
        self.tracking = false;
        self.start_snap(animate, theme);
        Some(WorkspaceSwipeInput {
            phase: WorkspaceSwipePhase::Cancel,
            horizontal: 0.0,
            vertical: 0.0,
        })
    }

    /// The strip offset while a gesture is tracking, `None` otherwise.
    pub(crate) const fn tracking_offset(&self) -> Option<f32> {
        if self.tracking {
            Some(self.visual_offset_x)
        } else {
            None
        }
    }

    /// Returns `(visual_offset_x, animating)` for rendering the sidebar slide.
    /// Stops immediately when `animating == false` (zero idle CPU).
    pub(crate) fn sample_offset(&mut self, now: Instant) -> (f32, bool) {
        if self.tracking {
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
        self.cumulative_x = 0.0;
        self.cumulative_y = 0.0;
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

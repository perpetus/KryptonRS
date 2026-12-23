use crate::metrics::workspace_swipe::{
    ACTIVATION_DELTA, ADD_THRESHOLD, AXIS_DOMINANCE, AXIS_LOCK_DELTA,
};
use crate::model::workspace_swipe::{
    WorkspaceSwipeDirection, WorkspaceSwipeInput, WorkspaceSwipePhase, WorkspaceSwipeResult,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tracking {
    #[default]
    Inactive,
    Undecided,
    Horizontal,
    Adding,
    Vertical,
    Switched,
}

fn direction_of(horizontal: f32) -> WorkspaceSwipeDirection {
    if horizontal > 0.0 {
        WorkspaceSwipeDirection::Next
    } else {
        WorkspaceSwipeDirection::Previous
    }
}

/// A gesture can switch once, on the way or as the fingers lift.
#[derive(Debug, Default)]
pub struct WorkspaceSwipeState {
    tracking: Tracking,
}

impl WorkspaceSwipeState {
    /// Clears the gesture, including the one-switch latch.
    pub fn reset(&mut self) {
        self.tracking = Tracking::Inactive;
    }

    /// Routes one input update and optionally selects the neighboring space.
    #[must_use]
    pub fn update(
        &mut self,
        input: WorkspaceSwipeInput,
        add_width: Option<f32>,
    ) -> WorkspaceSwipeResult {
        match input.phase {
            WorkspaceSwipePhase::End if self.tracking == Tracking::Adding => {
                self.reset();
                return WorkspaceSwipeResult {
                    consume: true,
                    create: add_width
                        .is_some_and(|width| input.horizontal >= width * ADD_THRESHOLD),
                    ..WorkspaceSwipeResult::default()
                };
            }
            WorkspaceSwipePhase::End => {
                let direction = self.direction_at_lift(input, add_width);
                self.reset();
                return WorkspaceSwipeResult {
                    consume: direction.is_some(),
                    direction,
                    ..WorkspaceSwipeResult::default()
                };
            }
            WorkspaceSwipePhase::Cancel => {
                self.reset();
                return WorkspaceSwipeResult::default();
            }
            WorkspaceSwipePhase::Begin => {
                self.tracking = Tracking::Undecided;
                return WorkspaceSwipeResult::default();
            }
            WorkspaceSwipePhase::Update => {}
        }
        if !input.horizontal.is_finite() || !input.vertical.is_finite() {
            self.reset();
            return WorkspaceSwipeResult::default();
        }
        match self.tracking {
            Tracking::Inactive | Tracking::Vertical => return WorkspaceSwipeResult::default(),
            Tracking::Switched => {
                return WorkspaceSwipeResult {
                    consume: true,
                    ..WorkspaceSwipeResult::default()
                };
            }
            Tracking::Adding => {
                return add_width.map_or_else(WorkspaceSwipeResult::default, |width| {
                    let value = input.horizontal / (width * ADD_THRESHOLD);
                    let excess = if value < 0.0 {
                        value
                    } else {
                        (value - 1.0).max(0.0)
                    };
                    let damped =
                        0.2 * (1.0 - (-(excess.abs() * 0.08) / 0.2).exp()) * excess.signum();
                    WorkspaceSwipeResult {
                        consume: true,
                        add_progress: Some(value.clamp(0.0, 1.0) + damped),
                        ..WorkspaceSwipeResult::default()
                    }
                });
            }
            Tracking::Undecided | Tracking::Horizontal => {}
        }
        if self.tracking == Tracking::Horizontal && input.horizontal > 0.0 && add_width.is_some() {
            self.tracking = Tracking::Adding;
            return self.update(input, add_width);
        }

        let horizontal = input.horizontal.abs();
        let vertical = input.vertical.abs();
        if horizontal.max(vertical) >= AXIS_LOCK_DELTA {
            if vertical >= horizontal * AXIS_DOMINANCE {
                self.tracking = Tracking::Vertical;
                return WorkspaceSwipeResult::default();
            }
            if horizontal >= vertical * AXIS_DOMINANCE {
                self.tracking = Tracking::Horizontal;
            }
        }
        if self.tracking == Tracking::Horizontal && horizontal >= ACTIVATION_DELTA {
            self.tracking = Tracking::Switched;
            return WorkspaceSwipeResult {
                consume: true,
                direction: Some(direction_of(input.horizontal)),
                ..WorkspaceSwipeResult::default()
            };
        }
        WorkspaceSwipeResult {
            consume: horizontal != 0.0,
            ..WorkspaceSwipeResult::default()
        }
    }

    /// The space a flick reaches that lifted before it got there.
    fn direction_at_lift(
        &self,
        input: WorkspaceSwipeInput,
        add_width: Option<f32>,
    ) -> Option<WorkspaceSwipeDirection> {
        let horizontal = input.horizontal.abs();
        let adds = input.horizontal > 0.0 && add_width.is_some();
        (self.tracking == Tracking::Horizontal && !adds && horizontal >= ACTIVATION_DELTA)
            .then(|| direction_of(input.horizontal))
    }
}

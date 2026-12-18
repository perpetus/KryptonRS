use crate::metrics::workspace_swipe::{ACTIVATION_DELTA, AXIS_DOMINANCE, AXIS_LOCK_DELTA};
use crate::model::workspace_swipe::{
    WorkspaceSwipeDirection, WorkspaceSwipeInput, WorkspaceSwipePhase, WorkspaceSwipeResult,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tracking {
    #[default]
    Inactive,
    Undecided,
    Horizontal,
    Vertical,
    Switched,
}

/// A gesture can switch once, including its inertial continuation.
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
    pub fn update(&mut self, input: WorkspaceSwipeInput) -> WorkspaceSwipeResult {
        match input.phase {
            WorkspaceSwipePhase::End | WorkspaceSwipePhase::Cancel => {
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
                    direction: None,
                };
            }
            Tracking::Undecided | Tracking::Horizontal => {}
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
            let direction = if input.horizontal > 0.0 {
                WorkspaceSwipeDirection::Next
            } else {
                WorkspaceSwipeDirection::Previous
            };
            return WorkspaceSwipeResult {
                consume: true,
                direction: Some(direction),
            };
        }
        WorkspaceSwipeResult {
            consume: horizontal != 0.0,
            direction: None,
        }
    }
}

//! One piece of a setup screen arriving, resting or leaving.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{AnyElement, SubtreeTransform, point, px, transformed};
use kr_ui::tokens::motion::{CubicBezier, SpringParams};

use super::motion::{Clock, Spring, Tween};

/// Where a part is drawn relative to its place, and how opaque it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
}

impl Pose {
    pub(super) const REST: Self = Self {
        x: 0.0,
        y: 0.0,
        opacity: 1.0,
    };
    const GONE: Self = Self {
        x: 0.0,
        y: 0.0,
        opacity: 0.0,
    };

    fn toward(self, to: Self, t: f32) -> Self {
        Self {
            x: (to.x - self.x).mul_add(t, self.x),
            y: (to.y - self.y).mul_add(t, self.y),
            opacity: (to.opacity - self.opacity).mul_add(t, self.opacity),
        }
    }

    /// Draws `child` in this pose, with its hit boxes.
    pub(super) fn apply(self, child: impl IntoElement) -> AnyElement {
        if self == Self::REST {
            return child.into_any_element();
        }
        transformed(
            child,
            SubtreeTransform {
                offset: point(px(self.x), px(self.y)),
                opacity: self.opacity.clamp(0.0, 1.0),
                ..SubtreeTransform::default()
            },
        )
        .into_any_element()
    }
}

/// How a part leaves its screen.
#[derive(Clone, Copy)]
pub(super) struct Recede {
    pub ms: f32,
    pub delay_ms: f32,
    pub curve: CubicBezier,
    pub to: (f32, f32),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Part {
    Rest,
    Hidden,
    /// Springs in from a shifted, transparent start.
    Rising {
        from: Pose,
        progress: Spring,
    },
    Leaving {
        from: Pose,
        to: Pose,
        progress: Tween,
    },
}

impl Part {
    /// Rises from `from` after `delay_ms`, invisible until then.
    pub(super) fn rise(
        from: (f32, f32),
        spring: SpringParams,
        delay_ms: f32,
        clock: Clock,
    ) -> Self {
        if !clock.animate {
            return Self::Rest;
        }
        Self::Rising {
            from: Pose {
                x: from.0,
                y: from.1,
                opacity: 0.0,
            },
            progress: Spring::run(0.0, 1.0, spring, clock.after(delay_ms), clock),
        }
    }

    /// Leaves from wherever the part is now.
    pub(super) fn leave(self, recede: Recede, clock: Clock) -> Self {
        if !clock.animate {
            return Self::Hidden;
        }
        Self::Leaving {
            from: self.pose(clock.now),
            to: Pose {
                x: recede.to.0,
                y: recede.to.1,
                opacity: 0.0,
            },
            progress: Tween::run(0.0, 1.0, recede.ms, recede.delay_ms, recede.curve, clock),
        }
    }

    pub(super) fn pose(&self, now: Instant) -> Pose {
        match self {
            Self::Rest => Pose::REST,
            Self::Hidden => Pose::GONE,
            Self::Rising { from, progress } => from.toward(Pose::REST, progress.value(now)),
            Self::Leaving { from, to, progress } => from.toward(*to, progress.value(now)),
        }
    }

    /// Whether a later frame still differs. A rise ends exactly at rest.
    pub(super) fn step(&mut self, now: Instant) -> bool {
        match self {
            Self::Rest | Self::Hidden => false,
            Self::Rising { progress, .. } => {
                let moving = progress.moving(now, 0.001);
                if !moving {
                    *self = Self::Rest;
                }
                moving
            }
            Self::Leaving { progress, .. } => progress.moving(now),
        }
    }
}

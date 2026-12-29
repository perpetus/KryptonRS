//! How far something that follows the pointer has come in.

use std::time::{Duration, Instant};

/// A fade towards the pointer's presence: it arrives fast and leaves slowly at
/// first, and turning back halfway takes half as long.
#[derive(Default)]
pub(crate) struct Level {
    over: bool,
    from: f32,
    started: Option<Instant>,
    duration: Duration,
}

impl Level {
    pub(crate) fn aim(&mut self, over: bool, now: Instant, duration: Duration) {
        if self.over == over {
            return;
        }
        let from = self.at(now);
        let target = if over { 1.0 } else { 0.0 };
        *self = Self {
            over,
            from,
            started: Some(now),
            duration: duration.mul_f32((target - from).abs()),
        };
    }

    pub(crate) fn at(&self, now: Instant) -> f32 {
        let target = if self.over { 1.0 } else { 0.0 };
        if !self.running(now) {
            return target;
        }
        let elapsed = self
            .started
            .map_or(0.0, |started| now.duration_since(started).as_secs_f32());
        let time = elapsed / self.duration.as_secs_f32();
        let eased = if self.over {
            1.0 - (1.0 - time) * (1.0 - time)
        } else {
            time * time
        };
        self.from + (target - self.from) * eased
    }

    pub(crate) fn running(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|started| now.duration_since(started) < self.duration)
    }
}

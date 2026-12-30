//! Timed fades sampled at one instant per frame, beside the shared springs.

use std::time::{Duration, Instant};

pub(super) use kr_ui::spring::{Clock, Spring};
use kr_ui::tokens::motion::CubicBezier;

/// A value eased over a fixed time.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
    curve: CubicBezier,
}

impl Tween {
    pub(super) const fn rest(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
            duration: Duration::ZERO,
            curve: CubicBezier::new(0.0, 0.0, 1.0, 1.0),
        }
    }

    /// Eases from `from` to `to` over `ms`, holding `from` for `delay_ms`.
    pub(super) fn run(
        from: f32,
        to: f32,
        ms: f32,
        delay_ms: f32,
        curve: CubicBezier,
        clock: Clock,
    ) -> Self {
        if !clock.animate || ms <= 0.0 {
            return Self::rest(to, clock.now);
        }
        Self {
            from,
            to,
            start: clock.after(delay_ms),
            duration: clock.span(ms),
            curve,
        }
    }

    pub(super) const fn target(&self) -> f32 {
        self.to
    }

    /// Eases on from the current value.
    pub(super) fn retarget(
        &mut self,
        to: f32,
        ms: f32,
        delay_ms: f32,
        curve: CubicBezier,
        clock: Clock,
    ) {
        *self = Self::run(self.value(clock.now), to, ms, delay_ms, curve, clock);
    }

    pub(super) fn value(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        let t = (elapsed / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        (self.to - self.from).mul_add(self.curve.evaluate(t), self.from)
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        !self.duration.is_zero() && now < self.start + self.duration
    }
}

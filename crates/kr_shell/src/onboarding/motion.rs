//! Springs and timed fades sampled at one instant per frame.
//!
//! A spring is solved in closed form from its start, so a frame that arrives
//! late lands where it should and nothing is stepped.

use std::time::{Duration, Instant};

use kr_ui::tokens::motion::{CubicBezier, SpringParams};

/// One render's time, with the motion settings that apply to it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pub now: Instant,
    /// Duration multiplier from the animation speed setting.
    pub speed: f32,
    pub animate: bool,
}

impl Clock {
    /// `ms` of motion as real time.
    pub(super) fn span(self, ms: f32) -> Duration {
        Duration::from_secs_f32((ms * self.speed).max(0.0) / 1000.0)
    }

    /// The instant `ms` of motion from now.
    pub(super) fn after(self, ms: f32) -> Instant {
        self.now + self.span(ms)
    }
}

/// A damped spring moving one value to its target.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spring {
    target: f32,
    /// Distance from the target and speed when the motion started.
    offset: f32,
    velocity: f32,
    start: Instant,
    /// Undamped angular frequency, in radians per second.
    omega: f32,
    zeta: f32,
}

impl Spring {
    /// A value at rest.
    pub(super) const fn rest(value: f32, now: Instant) -> Self {
        Self {
            target: value,
            offset: 0.0,
            velocity: 0.0,
            start: now,
            omega: 1.0,
            zeta: 1.0,
        }
    }

    /// Moves from `from` to `to`, holding `from` until `start`.
    pub(super) fn run(
        from: f32,
        to: f32,
        spring: SpringParams,
        start: Instant,
        clock: Clock,
    ) -> Self {
        if !clock.animate {
            return Self::rest(to, clock.now);
        }
        Self {
            target: to,
            offset: from - to,
            velocity: 0.0,
            start,
            omega: omega(spring, clock.speed),
            zeta: spring.damping_ratio,
        }
    }

    /// Turns toward `to`, keeping the current position and speed.
    pub(super) fn retarget(&mut self, to: f32, spring: SpringParams, clock: Clock) {
        if !clock.animate {
            *self = Self::rest(to, clock.now);
            return;
        }
        if (to - self.target).abs() < f32::EPSILON {
            return;
        }
        let (value, velocity) = self.state(clock.now);
        *self = Self {
            target: to,
            offset: value - to,
            velocity,
            start: clock.now,
            omega: omega(spring, clock.speed),
            zeta: spring.damping_ratio,
        };
    }

    pub(super) fn value(&self, now: Instant) -> f32 {
        self.state(now).0
    }

    /// Whether the value can still be further than `epsilon` from its target.
    pub(super) fn moving(&self, now: Instant, epsilon: f32) -> bool {
        let t = self.elapsed(now);
        let (first, second) = self.amplitudes();
        let envelope = if self.zeta < 1.0 {
            first.abs() + second.abs()
        } else {
            first.abs() + second.abs() * t
        };
        envelope * (-self.zeta * self.omega * t).exp() > epsilon
    }

    fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32()
    }

    fn damped(&self) -> f32 {
        self.omega * self.zeta.mul_add(-self.zeta, 1.0).max(0.0).sqrt()
    }

    /// The solution's two constants for this start.
    fn amplitudes(&self) -> (f32, f32) {
        let pull = (self.zeta * self.omega).mul_add(self.offset, self.velocity);
        if self.zeta < 1.0 {
            (self.offset, pull / self.damped())
        } else {
            (self.offset, pull)
        }
    }

    fn state(&self, now: Instant) -> (f32, f32) {
        let t = self.elapsed(now);
        if t <= 0.0 {
            return (self.target + self.offset, self.velocity);
        }
        let decay = self.zeta * self.omega;
        let fade = (-decay * t).exp();
        let (a, b) = self.amplitudes();
        let (shape, slope) = if self.zeta < 1.0 {
            let damped = self.damped();
            let (sin, cos) = (damped * t).sin_cos();
            (a * cos + b * sin, damped * (b * cos - a * sin))
        } else {
            (b.mul_add(t, a), b)
        };
        (
            fade.mul_add(shape, self.target),
            fade * decay.mul_add(-shape, slope),
        )
    }
}

fn omega(spring: SpringParams, speed: f32) -> f32 {
    std::f32::consts::TAU / (spring.period_ms * speed / 1000.0).max(0.001)
}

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

//! Springs sampled at one instant per frame.
//!
//! A spring is solved in closed form from its start, so a frame that arrives
//! late lands where it should and nothing is stepped.

use std::time::{Duration, Instant};

use crate::tokens::motion::SpringParams;

/// One render's time, with the motion settings that apply to it.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub now: Instant,
    /// Duration multiplier from the animation speed setting.
    pub speed: f32,
    pub animate: bool,
}

impl Clock {
    /// `ms` of motion as real time.
    #[must_use]
    pub fn span(self, ms: f32) -> Duration {
        Duration::from_secs_f32((ms * self.speed).max(0.0) / 1000.0)
    }

    /// The instant `ms` of motion from now.
    #[must_use]
    pub fn after(self, ms: f32) -> Instant {
        self.now + self.span(ms)
    }
}

/// A damped spring moving one value to its target.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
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
    #[must_use]
    pub const fn rest(value: f32, now: Instant) -> Self {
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
    #[must_use]
    pub fn run(from: f32, to: f32, spring: SpringParams, start: Instant, clock: Clock) -> Self {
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
    pub fn retarget(&mut self, to: f32, spring: SpringParams, clock: Clock) {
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

    #[must_use]
    pub const fn target(&self) -> f32 {
        self.target
    }

    #[must_use]
    pub fn value(&self, now: Instant) -> f32 {
        self.state(now).0
    }

    /// Whether the value can still be further than `epsilon` from its target.
    #[must_use]
    pub fn moving(&self, now: Instant, epsilon: f32) -> bool {
        let t = self.elapsed(now);
        if self.zeta > 1.0 {
            let ((slow, slow_rate), (fast, fast_rate)) = self.overdamped();
            let reach = slow.abs() * (-slow_rate * t).exp() + fast.abs() * (-fast_rate * t).exp();
            return reach > epsilon;
        }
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

    /// The solution's two constants for this start, up to critical damping.
    fn amplitudes(&self) -> (f32, f32) {
        let pull = (self.zeta * self.omega).mul_add(self.offset, self.velocity);
        if self.zeta < 1.0 {
            (self.offset, pull / self.damped())
        } else {
            (self.offset, pull)
        }
    }

    /// The two decays, each with its amplitude and rate, past critical damping.
    fn overdamped(&self) -> ((f32, f32), (f32, f32)) {
        let spread = self.zeta.mul_add(self.zeta, -1.0).max(0.0).sqrt();
        let slow_rate = self.omega * (self.zeta - spread);
        let fast_rate = self.omega * (self.zeta + spread);
        let slow = fast_rate.mul_add(self.offset, self.velocity) / (fast_rate - slow_rate);
        ((slow, slow_rate), (self.offset - slow, fast_rate))
    }

    fn state(&self, now: Instant) -> (f32, f32) {
        let t = self.elapsed(now);
        if t <= 0.0 {
            return (self.target + self.offset, self.velocity);
        }
        if self.zeta > 1.0 {
            let ((slow, slow_rate), (fast, fast_rate)) = self.overdamped();
            let slow = slow * (-slow_rate * t).exp();
            let fast = fast * (-fast_rate * t).exp();
            return (
                self.target + slow + fast,
                -(slow_rate * slow + fast_rate * fast),
            );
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

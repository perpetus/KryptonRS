//! The dictation light's animated values, for frames drawn here instead of by
//! the compositor (`voice_glow.cpp:529-581`).

use std::time::{Duration, Instant};

use kr_ui::tokens::{
    motion::curves,
    voice_glow::{
        ATTACK_MS, BREATHE_MS, FADE_IN_MS, FADE_OUT_MS, FLOW, FLOW_SPAN, HOLD_MS, IDLE_FLOW,
        RELEASE_MS, SURGE_MS, SURGE_SECONDS, WOBBLE_MS,
    },
};

/// The light at one moment.
#[derive(Clone, Copy, Debug)]
pub(super) struct VoiceSample {
    pub(super) opacity: f32,
    pub(super) breathe: f32,
    /// Turns of the wobble clock, in `[0, 1)`.
    pub(super) clock: f32,
    pub(super) level: f32,
    /// How far the lobes have flowed.
    pub(super) flow: f32,
}

pub(super) struct VoiceTimeline {
    started: Instant,
    fade: Fade,
    pulse: Option<Pulse>,
}

#[derive(Clone, Copy)]
struct Fade {
    from: f32,
    to: f32,
    started: Instant,
    milliseconds: f32,
}

/// One voice pulse, continuing from the values it interrupted.
#[derive(Clone, Copy)]
struct Pulse {
    started: Instant,
    from: f32,
    peak: f32,
    surge_from: f32,
    distance: f32,
}

impl VoiceTimeline {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            started: now,
            fade: Fade {
                from: 0.0,
                to: 1.0,
                started: now,
                milliseconds: FADE_IN_MS,
            },
            pulse: None,
        }
    }

    pub(super) fn fade(&mut self, visible: bool, now: Instant) {
        let (to, milliseconds) = if visible {
            (1.0, FADE_IN_MS)
        } else {
            (0.0, FADE_OUT_MS)
        };
        self.fade = Fade {
            from: self.fade.at(now),
            to,
            started: now,
            milliseconds,
        };
    }

    pub(super) fn pulse(&mut self, level: f32, now: Instant) {
        let peak = level.clamp(0.0, 1.0);
        self.pulse = Some(Pulse {
            started: now,
            from: self.pulse.map_or(0.0, |pulse| pulse.level(now)),
            peak,
            surge_from: self.pulse.map_or(0.0, |pulse| pulse.surge(now)),
            distance: FLOW * peak * SURGE_SECONDS,
        });
    }

    pub(super) fn sample(&self, now: Instant) -> VoiceSample {
        let elapsed = milliseconds(now, self.started);
        let turn = |period: f32| (elapsed % period) / period;
        let breath = turn(BREATHE_MS) * 2.0;
        let breathe = if breath < 1.0 {
            curves::VOICE_BREATHE.evaluate(breath)
        } else {
            1.0 - curves::VOICE_BREATHE.evaluate(breath - 1.0)
        };
        let surge = self.pulse.map_or(0.0, |pulse| pulse.surge(now));
        VoiceSample {
            opacity: self.fade.at(now),
            breathe,
            clock: turn(WOBBLE_MS),
            level: self.pulse.map_or(0.0, |pulse| pulse.level(now)),
            flow: turn(FLOW_SPAN / IDLE_FLOW * 1000.0).mul_add(FLOW_SPAN, surge),
        }
    }
}

impl Fade {
    fn at(&self, now: Instant) -> f32 {
        let t = (milliseconds(now, self.started) / self.milliseconds).min(1.0);
        (self.to - self.from).mul_add(curves::VOICE_FADE.evaluate(t), self.from)
    }
}

impl Pulse {
    fn level(&self, now: Instant) -> f32 {
        let elapsed = milliseconds(now, self.started);
        let top = self.from.max(self.peak);
        if elapsed < ATTACK_MS {
            let t = curves::VOICE_ATTACK.evaluate(elapsed / ATTACK_MS);
            return (top - self.from).mul_add(t, self.from);
        }
        let released = ((elapsed - ATTACK_MS - HOLD_MS) / RELEASE_MS).clamp(0.0, 1.0);
        top * (1.0 - curves::VOICE_RELEASE.evaluate(released))
    }

    fn surge(&self, now: Instant) -> f32 {
        let t = (milliseconds(now, self.started) / SURGE_MS).min(1.0);
        self.distance
            .mul_add(curves::VOICE_SURGE.evaluate(t), self.surge_from)
    }
}

fn milliseconds(now: Instant, since: Instant) -> f32 {
    const MILLISECOND: Duration = Duration::from_millis(1);
    now.saturating_duration_since(since)
        .div_duration_f32(MILLISECOND)
}

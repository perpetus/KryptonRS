//! RGB transition of the page-matched toolbar band.
use std::time::{Duration, Instant};

use gpui::{Rgba, Window};
use kr_ui::color::mix;

#[derive(Default)]
pub(crate) struct SeamlessBandMotion {
    target: Option<Rgba>,
    transition: Option<Transition>,
}

struct Transition {
    previous: Rgba,
    since: Instant,
    duration: Duration,
}

impl SeamlessBandMotion {
    pub(crate) fn sample(
        &mut self,
        target: Option<Rgba>,
        duration: Duration,
        window: &Window,
    ) -> Option<Rgba> {
        let now = Instant::now();
        if duration.is_zero() {
            self.transition = None;
        } else if self.target != target {
            self.transition = self.color(now).zip(target).map(|(previous, _)| Transition {
                previous,
                since: now,
                duration,
            });
        }
        self.target = target;
        if self
            .transition
            .as_ref()
            .is_some_and(|fade| now.saturating_duration_since(fade.since) >= fade.duration)
        {
            self.transition = None;
        }
        if self.transition.is_some() {
            window.request_animation_frame();
        }
        self.color(now)
    }

    fn color(&self, now: Instant) -> Option<Rgba> {
        self.target.map(|target| {
            self.transition.as_ref().map_or(target, |fade| {
                let position = now.saturating_duration_since(fade.since).as_secs_f32()
                    / fade.duration.as_secs_f32();
                mix(fade.previous, target, position)
            })
        })
    }
}

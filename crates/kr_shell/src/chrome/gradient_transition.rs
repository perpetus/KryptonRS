//! Shared start clock for workspace backdrop regions rasterized off-thread.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{App, Entity, EntityId};
use kr_ui::{ChromeInk, color::mix, tokens::motion::critical_spring};

use super::gradient_renderer::{GradientSurface, RenderedGradient};

#[derive(Clone)]
pub(crate) struct BlendBatch(Rc<BlendSync>);

struct BlendSync {
    members: [Option<EntityId>; 4],
    control_views: [EntityId; 2],
    remaining: Cell<usize>,
    started: Cell<Option<Instant>>,
    duration: Duration,
}

impl BlendBatch {
    pub(super) fn timing(&self) -> Option<(Instant, Duration)> {
        self.0
            .started
            .get()
            .map(|started| (started, self.0.duration))
    }

    pub(crate) fn new(
        members: [Option<&Entity<GradientSurface>>; 4],
        control_views: [EntityId; 2],
        duration: Duration,
    ) -> Self {
        let members = members.map(|member| member.map(Entity::entity_id));
        let remaining = members.iter().flatten().count();
        Self(Rc::new(BlendSync {
            remaining: Cell::new(remaining),
            members,
            control_views,
            started: Cell::new((remaining == 0).then(Instant::now)),
            duration,
        }))
    }

    pub(super) fn ready(&self, cx: &mut App) {
        let remaining = self.0.remaining.get().saturating_sub(1);
        self.0.remaining.set(remaining);
        if remaining == 0 && self.0.started.get().is_none() {
            self.0.started.set(Some(Instant::now()));
            for member in self.0.members.into_iter().flatten() {
                cx.notify(member);
            }
            for member in self.0.control_views {
                cx.notify(member);
            }
        }
    }

    pub(super) fn sample(&self, now: Instant) -> (f32, bool) {
        let Some(started) = self.0.started.get() else {
            return (0.0, false);
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= self.0.duration {
            return (1.0, false);
        }
        let phase = elapsed.as_secs_f32() / self.0.duration.as_secs_f32();
        // The reference translates the spring response into 33 linear CSS stops.
        let interval = phase * 32.0;
        let first = interval.floor();
        let a = critical_spring(first / 32.0);
        let b = critical_spring((first + 1.0) / 32.0);
        (a + (b - a) * (interval - first), true)
    }
}

pub(crate) struct ChromeInkBlend {
    pub(crate) from: ChromeInk,
    pub(crate) to: ChromeInk,
    pub(crate) clock: BlendBatch,
}

impl ChromeInkBlend {
    pub(crate) fn sample(&self, now: Instant) -> (ChromeInk, bool) {
        let (fraction, running) = self.clock.sample(now);
        (
            ChromeInk {
                text: mix(self.from.text, self.to.text, fraction),
                muted: mix(self.from.muted, self.to.muted, fraction),
                icon: mix(self.from.icon, self.to.icon, fraction),
                pill: mix(self.from.pill, self.to.pill, fraction),
            },
            running,
        )
    }
}

pub(super) struct GradientTransition {
    pub(super) previous: RenderedGradient,
    pub(super) batch: BlendBatch,
    pub(super) waiting: bool,
    pub(super) from: f32,
}

impl GradientTransition {
    pub(super) fn release(&mut self, cx: &mut App) {
        if std::mem::take(&mut self.waiting) {
            self.batch.ready(cx);
        }
    }
}

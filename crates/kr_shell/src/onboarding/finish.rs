//! Setup giving the window back (`OnboardingView::Finish`).
//!
//! After an answered setup the card becomes the address field: its content
//! lifts away, its surface takes the field's place, and everything melts into
//! the page. A skipped setup fades out as it is.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{AnyElement, BoxShadow, div, point, px};
use kr_core::{core::geometry::Rect, presentation::onboarding::geometry::ReadyTarget};
use kr_ui::tokens::{motion::curves, settings::ONBOARDING};

use super::{
    motion::{Clock, Spring, Tween},
    part::{Part, Pose},
    stage::lift_away,
    style::OnboardingStyle,
};

/// The card's surface on its way to the address field.
struct Morph {
    header: Part,
    body: Part,
    actions: Part,
    edges: [Spring; 4],
    radius: Spring,
}

pub(super) struct Exit {
    morph: Option<Morph>,
    fade: Tween,
}

impl Exit {
    pub(super) fn new(
        completed: bool,
        card: (Rect, f32),
        target: &ReadyTarget,
        clock: Clock,
    ) -> Self {
        let settle = if completed {
            ONBOARDING.exit_ms + curves::ONBOARDING_MORPH_SPRING.period_ms
        } else {
            0.0
        };
        let fade = Tween::run(
            1.0,
            0.0,
            ONBOARDING.finish_fade_ms,
            settle,
            curves::ONBOARDING_FINISH,
            clock,
        );
        let (rect, radius) = card;
        let morph = (completed && clock.animate).then(|| {
            let start = clock.after(ONBOARDING.exit_ms);
            let spring =
                |from, to| Spring::run(from, to, curves::ONBOARDING_MORPH_SPRING, start, clock);
            Morph {
                header: Part::Rest.leave(lift_away(0.0), clock),
                body: Part::Rest.leave(lift_away(1.0), clock),
                actions: Part::Rest.leave(lift_away(2.0), clock),
                edges: [
                    spring(rect.x, target.bounds.x),
                    spring(rect.y, target.bounds.y),
                    spring(rect.width, target.bounds.width),
                    spring(rect.height, target.bounds.height),
                ],
                radius: spring(radius, target.radius),
            }
        });
        Self { morph, fade }
    }

    pub(super) fn done(&self, now: Instant) -> bool {
        !self.fade.moving(now)
    }

    /// Opacity of the whole of a skipped setup.
    pub(super) fn root(&self, now: Instant) -> f32 {
        if self.morph.is_some() {
            1.0
        } else {
            self.fade.value(now)
        }
    }

    /// Opacity of the page and the veil behind the morphing surface.
    pub(super) fn backdrop(&self, now: Instant) -> f32 {
        if self.morph.is_some() {
            self.fade.value(now)
        } else {
            1.0
        }
    }

    /// Where the card's header, body and actions are, once its surface has
    /// left them.
    pub(super) fn poses(&self, now: Instant) -> Option<[Pose; 3]> {
        let morph = self.morph.as_ref()?;
        Some([&morph.header, &morph.body, &morph.actions].map(|part| part.pose(now)))
    }

    /// The card's surface by itself.
    pub(super) fn surface(
        &self,
        client: Rect,
        style: &OnboardingStyle,
        shadows: bool,
        now: Instant,
    ) -> Option<AnyElement> {
        let morph = self.morph.as_ref()?;
        let [x, y, width, height] = morph.edges.map(|edge| edge.value(now));
        let shadow = BoxShadow {
            color: ONBOARDING.card_shadow.into(),
            offset: point(px(0.0), ONBOARDING.card_shadow_offset),
            blur_radius: ONBOARDING.card_shadow_blur,
            spread_radius: px(0.0),
            inset: false,
        };
        Some(
            div()
                .absolute()
                .left(px(x - client.x))
                .top(px(y - client.y))
                .w(px(width.max(0.0)))
                .h(px(height.max(0.0)))
                .rounded(px(morph.radius.value(now).max(0.0)))
                .border_1()
                .border_color(style.border)
                .bg(style.card)
                .when(shadows && !style.high_contrast, |surface| {
                    surface.shadow(vec![shadow])
                })
                .opacity(self.fade.value(now))
                .into_any_element(),
        )
    }
}

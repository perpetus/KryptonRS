//! An answer flying to the control it now lives in (`OnboardingView::Fly`).

use std::time::Instant;

use gpui::prelude::*;
use gpui::{AnyElement, ObjectFit, SubtreeTransform, div, img, point, px, transformed};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::ImageId,
    },
    model::onboarding::OnboardingFlight,
};
use kr_ui::{
    ActiveTheme as _, IconRole, IconView,
    tokens::{
        motion::{CubicBezier, curves},
        settings::ONBOARDING,
    },
};

use super::{
    choice::TILE,
    motion::{Clock, Spring, Tween},
    ui::Ui,
};

/// The answer stays opaque for this share of its trip.
const HELD: f32 = 0.7;
/// The ring starts once the spring has nearly arrived.
const RING_DELAY: f32 = 0.6;
const LEAST_SCALE: f32 = 0.3;
const GLYPH_SCALE: f32 = 0.75;
const LINEAR: CubicBezier = CubicBezier::new(0.0, 0.0, 1.0, 1.0);

struct Trip {
    from: Point,
    to: Point,
    icon: Option<ImageId>,
    travel: Spring,
    /// The answer's scale where it lands.
    landed: f32,
    fade: Tween,
    ring: f32,
    spread: Tween,
}

pub(super) struct Flight {
    serial: u32,
    trip: Option<Trip>,
}

fn center(rect: Rect) -> Point {
    Point {
        x: rect.x + rect.width / 2.0,
        y: rect.y + rect.height / 2.0,
    }
}

impl Flight {
    pub(super) const fn new(serial: u32) -> Self {
        Self { serial, trip: None }
    }

    /// Whether `flight` hasn't been shown yet.
    pub(super) const fn is_new(&self, flight: &OnboardingFlight) -> bool {
        flight.serial != self.serial
    }

    /// Sends the answer from `from` to `landing`, both in client DIPs.
    pub(super) fn start(
        &mut self,
        flight: &OnboardingFlight,
        from: Rect,
        landing: Option<Rect>,
        clock: Clock,
        (fast_ms, slow_ms): (f32, f32),
    ) {
        self.serial = flight.serial;
        let Some(target) = landing.filter(|_| clock.animate && flight.serial != 0) else {
            return;
        };
        let least = target.width.min(target.height);
        let period = curves::ONBOARDING_LAND_SPRING.period_ms;
        let total = period + fast_ms;
        self.trip = Some(Trip {
            from: center(from),
            to: center(target),
            icon: flight.icon,
            travel: Spring::run(0.0, 1.0, curves::ONBOARDING_LAND_SPRING, clock.now, clock),
            landed: (least / f32::from(TILE)).clamp(LEAST_SCALE, 1.0),
            fade: Tween::run(1.0, 0.0, total * (1.0 - HELD), total * HELD, LINEAR, clock),
            ring: least.max(1.0),
            spread: Tween::run(
                0.0,
                1.0,
                slow_ms,
                period * RING_DELAY,
                curves::ONBOARDING_EASE_OUT,
                clock,
            ),
        });
    }

    /// Whether the answer is still on its way.
    pub(super) fn step(&mut self, now: Instant) -> bool {
        let moving = self
            .trip
            .as_ref()
            .is_some_and(|trip| trip.fade.moving(now) || trip.spread.moving(now));
        if !moving {
            self.trip = None;
        }
        moving
    }

    pub(super) fn element(&self, ui: &Ui<'_, '_>, client: Rect) -> Option<AnyElement> {
        let trip = self.trip.as_ref()?;
        let now = ui.clock.now;
        let style = ui.style;
        let at = trip.travel.value(now);
        let icon = trip.icon.and_then(|id| ui.session.resolve_image(id));
        let icon = match icon {
            Some(image) => img(image)
                .size(ONBOARDING.icon_size)
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => IconView::new(IconRole::Lock)
                .size(ONBOARDING.icon_size * GLYPH_SCALE)
                .color(style.accent)
                .into_any_element(),
        };
        let half = f32::from(TILE) / 2.0;
        let answer = transformed(
            div()
                .absolute()
                .left(px(trip.from.x - client.x - half))
                .top(px(trip.from.y - client.y - half))
                .size(TILE)
                .rounded(
                    ui.cx
                        .theme()
                        .corner(|corners| corners.tile, ONBOARDING.icon_radius),
                )
                .bg(style.tile)
                .flex()
                .items_center()
                .justify_center()
                .child(icon),
            SubtreeTransform {
                offset: point(
                    px((trip.to.x - trip.from.x) * at),
                    px((trip.to.y - trip.from.y) * at),
                ),
                scale: (trip.landed - 1.0).mul_add(at, 1.0),
                opacity: trip.fade.value(now),
                ..SubtreeTransform::default()
            },
        );
        let spread = trip.spread.value(now);
        let ring = transformed(
            div()
                .absolute()
                .left(px(trip.to.x - client.x - trip.ring / 2.0))
                .top(px(trip.to.y - client.y - trip.ring / 2.0))
                .size(px(trip.ring))
                .rounded(px(trip.ring / 2.0))
                .border(ONBOARDING.ring_stroke)
                .border_color(style.accent),
            SubtreeTransform {
                scale: (ONBOARDING.ring_scale - 1.0).mul_add(spread, 1.0),
                opacity: 1.0 - spread,
                ..SubtreeTransform::default()
            },
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(answer)
                .child(ring)
                .into_any_element(),
        )
    }
}

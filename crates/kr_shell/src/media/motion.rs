//! Bounded media-card snapshots that keep exiting visuals out of input routing.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, Bounds, IntoElement, Pixels, SubtreeTransform, canvas, div, point, prelude::*,
    transformed,
};
use kr_core::core::ids::MediaId;
use kr_ui::{Theme, tokens::library::MEDIA_CONTROLS};

use super::{card::MediaCardView, deck::STACK_EASE};

const MAX_CARDS: usize = kr_core::metrics::library::MAX_MEDIA_CARDS;

#[derive(Clone)]
struct Measured {
    card: MediaCardView,
    bounds: Bounds<Pixels>,
    pose: SubtreeTransform,
}

#[derive(Clone, Copy, PartialEq)]
struct DeckViewport {
    bounds: Bounds<Pixels>,
    window: gpui::Size<Pixels>,
    scale: f32,
}

struct Exit {
    previous: Measured,
    viewport: DeckViewport,
    started: Instant,
    duration: Duration,
}

#[derive(Default)]
pub(super) struct DeckExits {
    measured: Rc<RefCell<[Option<Measured>; MAX_CARDS]>>,
    viewport: Rc<Cell<Option<DeckViewport>>>,
    exits: Vec<Exit>,
}

impl DeckExits {
    pub(super) fn capture_viewport(&self) -> impl IntoElement {
        let viewport = Rc::clone(&self.viewport);
        canvas(
            move |bounds, window, _| {
                viewport.set(Some(DeckViewport {
                    bounds: window.visual_bounds(bounds),
                    window: window.viewport_size(),
                    scale: window.scale_factor(),
                }));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn capture(
        &self,
        card: MediaCardView,
        slot: usize,
        pose: SubtreeTransform,
        blur: Pixels,
    ) -> AnyElement {
        let measured = Rc::clone(&self.measured);
        let previous = card.decorative();
        let probe = canvas(
            move |bounds, window, _| {
                if let Some(slot) = measured.borrow_mut().get_mut(slot) {
                    *slot = Some(Measured {
                        card: previous,
                        bounds: window.visual_bounds(bounds),
                        pose,
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        transformed(div().relative().w_full().child(card).child(probe), pose)
            .gaussian_blur(blur)
            .into_any_element()
    }

    pub(super) fn finish(&mut self) {
        self.exits.clear();
        self.measured.borrow_mut().fill(None);
        self.viewport.set(None);
    }

    pub(super) fn reconcile(
        &mut self,
        keep: impl Fn(MediaId) -> bool,
        animated: bool,
        obscured: bool,
        theme: &Theme,
        now: Instant,
    ) {
        let Some(viewport) = self.viewport.get().filter(|_| animated) else {
            self.finish();
            return;
        };
        if !obscured {
            self.exits.retain(|exit| !keep(exit.previous.card.id()));
        }
        let duration = theme.duration(MEDIA_CONTROLS.reveal_ms);
        for slot in self.measured.borrow_mut().iter_mut() {
            let Some(measured) = slot.take_if(|card| !keep(card.card.id())) else {
                continue;
            };
            if self.exits.len() < MAX_CARDS && measured.bounds.size.height > Pixels::ZERO {
                self.exits.push(Exit {
                    previous: measured,
                    viewport,
                    started: now,
                    duration,
                });
            }
        }
    }

    pub(super) fn advance(&mut self, now: Instant, window: &gpui::Window) -> bool {
        let scale = window.scale_factor().to_bits();
        let size = window.viewport_size();
        self.exits.retain(|exit| {
            now.saturating_duration_since(exit.started) < exit.duration
                && exit.viewport.scale.to_bits() == scale
                && exit.viewport.window == size
        });
        !self.exits.is_empty()
    }

    pub(super) fn render(&self, now: Instant) -> impl Iterator<Item = AnyElement> {
        self.exits.iter().map(move |exit| {
            let elapsed = now.saturating_duration_since(exit.started);
            let fraction = STACK_EASE.evaluate(elapsed.as_secs_f32() / exit.duration.as_secs_f32());
            let measured = &exit.previous;
            let at = measured.bounds;
            let root = exit.viewport.bounds;
            let scale = measured.pose.scale;
            div()
                .absolute()
                .left(at.origin.x - root.origin.x)
                .bottom(root.bottom() - at.bottom() - MEDIA_CONTROLS.appear_offset * fraction)
                .w(at.size.width / scale)
                .h(at.size.height)
                .child(
                    transformed(
                        measured.card.clone(),
                        SubtreeTransform {
                            scale,
                            origin: point(0.0, 0.0),
                            opacity: measured.pose.opacity * (1.0 - fraction),
                            ..SubtreeTransform::default()
                        },
                    )
                    .gaussian_blur(MEDIA_CONTROLS.exit_blur * fraction),
                )
                .into_any_element()
        })
    }
}

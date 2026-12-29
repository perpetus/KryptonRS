//! A small part of a view that moves or fades by itself.
//!
//! `with_animation` draws the whole view around its element on every frame:
//! for a switch on a long page, that is the page. A [`Glide`] paints its part
//! in a view of its own, and only that view is drawn while it plays.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, ElementId, Entity, IntoElement, Pixels, Refineable as _, Render,
    RenderOnce, Style, StyleRefinement, Window, canvas, point, prelude::*, size,
};

type Easing = Rc<dyn Fn(f32) -> f32>;
type Paint = Rc<dyn Fn(f32, Bounds<Pixels>, &mut Window, &mut App)>;

/// Paints over its parent while it plays, and as it ended from then on. A new
/// id plays it again.
#[derive(IntoElement)]
pub struct Glide {
    id: ElementId,
    duration: Duration,
    easing: Easing,
    paint: Paint,
}

impl Glide {
    /// `paint` gets how far the motion is, eased, and the parent's inside.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        duration: Duration,
        easing: impl Fn(f32) -> f32 + 'static,
        paint: impl Fn(f32, Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            duration,
            easing: Rc::new(easing),
            paint: Rc::new(paint),
        }
    }
}

/// Paints a box at `bounds` within `area`, on the pixels its layout would put
/// it on.
pub(crate) fn paint_box(
    style: &StyleRefinement,
    bounds: Bounds<Pixels>,
    area: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let scale = window.scale_factor();
    let snap = |length: Pixels| {
        let scaled = f32::from(length) * scale;
        gpui::px((scaled.abs() - 0.5).ceil().copysign(scaled) / scale)
    };
    let bounds = Bounds::new(
        area.origin + point(snap(bounds.origin.x), snap(bounds.origin.y)),
        size(snap(bounds.size.width), snap(bounds.size.height)),
    );
    let mut painted = Style::default();
    painted.refine(style);
    painted.paint(bounds, window, cx, |_, _| {});
}

/// The view apart from the keyed state around it, whose changes redraw the
/// view it is used in.
struct Held(Entity<Gliding>);

struct Gliding {
    started: Instant,
    duration: Duration,
    easing: Easing,
    paint: Paint,
}

impl RenderOnce for Glide {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            duration,
            easing,
            paint,
        } = self;
        let first = Rc::clone(&paint);
        let held = window.use_keyed_state(id, cx, |_, cx| {
            Held(cx.new(|_| Gliding {
                started: Instant::now(),
                duration,
                easing,
                paint: first,
            }))
        });
        let view = held.read(cx).0.clone();
        // The colours may have changed with the view around it.
        view.update(cx, |view, _| view.paint = paint);
        view
    }
}

impl Render for Gliding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = if cx.reduce_motion() || self.duration.is_zero() {
            1.0
        } else {
            (self.started.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
        };
        if progress < 1.0 {
            window.request_animation_frame();
        }
        let progress = (self.easing)(progress);
        let paint = Rc::clone(&self.paint);
        canvas(
            |_, _, _| {},
            move |area, (), window, cx| paint(progress, area, window, cx),
        )
        .absolute()
        .inset_0()
    }
}

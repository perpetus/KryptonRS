//! The caret. It glides to its new place while the text changes at once.
//!
//! It is a view of its own, so that a glide redraws nothing but the caret.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    Bounds, ContentMask, Context, Pixels, Point, Rgba, WeakEntity, Window, canvas, fill, point,
};

use super::TextInput;
use crate::{
    ActiveTheme as _,
    tokens::motion::{CARET_GLIDE_MS, curves},
};

/// Where the field has its caret.
#[derive(Clone, Copy)]
pub(super) struct Stop {
    /// Its place in the text, and the text's length.
    pub(super) text: (usize, usize),
    /// Its place on screen, from the field's corner.
    pub(super) bounds: Bounds<Pixels>,
    pub(super) ink: Rgba,
}

/// What the field tells its caret as it is painted.
#[derive(Clone, Default)]
pub(super) struct CaretLink {
    stop: Rc<Cell<Option<Stop>>>,
    glide: Rc<RefCell<Glide>>,
}

impl CaretLink {
    /// The caret's place in this frame, if the field shows one.
    pub(super) fn set(&self, stop: Option<Stop>) {
        self.stop.set(stop);
    }

    /// Puts the caret straight where the field has it next.
    pub(super) fn jump(&self) {
        self.glide.borrow_mut().rest();
    }
}

/// The way from one stop to the next. It starts from wherever the caret is.
#[derive(Default)]
struct Glide {
    to: Option<Target>,
    from: Point<Pixels>,
    started: Option<Instant>,
    duration: Duration,
}

#[derive(Clone, Copy)]
struct Target {
    text: (usize, usize),
    at: Point<Pixels>,
}

impl Glide {
    fn rest(&mut self) {
        self.to = None;
        self.started = None;
    }

    /// Where to draw the caret now. It glides when it moves in the text, and
    /// stays with the text when that scrolls or gets another size.
    fn follow(&mut self, stop: &Stop, duration: Duration, now: Instant) -> Point<Pixels> {
        let next = Target {
            text: stop.text,
            at: stop.bounds.origin,
        };
        match self.to.replace(next) {
            Some(last) if last.at == next.at => {}
            Some(last) if last.text != next.text && !duration.is_zero() => {
                self.from = self.place(last.at, now);
                self.started = Some(now);
                self.duration = duration;
            }
            _ => self.started = None,
        }
        self.place(next.at, now)
    }

    fn place(&self, to: Point<Pixels>, now: Instant) -> Point<Pixels> {
        let Some(elapsed) = self.elapsed(now) else {
            return to;
        };
        let way = curves::CARET_GLIDE.evaluate(elapsed.as_secs_f32() / self.duration.as_secs_f32());
        point(
            self.from.x + (to.x - self.from.x) * way,
            self.from.y + (to.y - self.from.y) * way,
        )
    }

    fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.started
            .map(|started| now.duration_since(started))
            .filter(|elapsed| *elapsed < self.duration)
    }
}

pub(super) struct Caret {
    field: WeakEntity<TextInput>,
    link: CaretLink,
}

impl Caret {
    pub(super) const fn new(field: WeakEntity<TextInput>, link: CaretLink) -> Self {
        Self { field, link }
    }
}

impl Render for Caret {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The field moves the caret, so a change to it draws the caret again.
        if let Some(field) = self.field.upgrade() {
            let _field = field.read(cx);
        }
        let theme = cx.theme();
        let duration = if theme.animations_enabled(cx) {
            theme.duration(CARET_GLIDE_MS)
        } else {
            Duration::ZERO
        };
        let link = self.link.clone();
        canvas(
            |_, _, _| (),
            move |field, (), window, _| {
                let mut glide = link.glide.borrow_mut();
                let Some(stop) = link.stop.get() else {
                    glide.rest();
                    return;
                };
                let now = Instant::now();
                let at = field.origin + glide.follow(&stop, duration, now);
                window.with_content_mask(Some(ContentMask { bounds: field }), |window| {
                    window.paint_quad(fill(Bounds::new(at, stop.bounds.size), stop.ink));
                });
                if glide.elapsed(now).is_some() {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

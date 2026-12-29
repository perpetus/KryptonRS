//! A button that comes and goes with the highlight of the row it is in.
//!
//! It redraws itself while it fades, not the list around it, and nothing of it
//! exists while the pointer is elsewhere.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, ElementId, Entity, Render, StyleRefinement, Window, div};

use super::{ClickHandler, Face};
use crate::{ActiveTheme as _, HoverLink, hover_fill::Level, tokens::tabs::TAB_HOVER};

/// What the row keeps between frames.
struct Held {
    reveal: Entity<Reveal>,
    /// What the reveal shows once it caught up.
    shown: RefCell<Shown>,
    handler: Rc<RefCell<Option<ClickHandler>>>,
}

#[derive(Clone)]
struct Shown {
    face: Face,
    link: HoverLink,
}

impl Shown {
    fn same(&self, other: &Self) -> bool {
        self.face == other.face && self.link.same(&other.link)
    }
}

pub(super) fn button(
    face: Face,
    link: HoverLink,
    on_click: Option<ClickHandler>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let key = ElementId::from((face.id.clone(), "reveal"));
    let place = StyleRefinement::default().flex_none().size(face.side(cx));
    let shown = Shown { face, link };
    let held = window.use_keyed_state(key, cx, |_, cx| {
        let handler = Rc::default();
        Held {
            reveal: cx.new(|_| Reveal {
                shown: shown.clone(),
                handler: Rc::clone(&handler),
                level: Level::default(),
                watched: Cell::new(false),
            }),
            shown: RefCell::new(shown.clone()),
            handler,
        }
    });
    let held = held.read(cx);
    *held.handler.borrow_mut() = on_click;
    let reveal = held.reveal.clone();
    if !held.shown.borrow().same(&shown) {
        *held.shown.borrow_mut() = shown.clone();
        // The reveal notifies itself, so it updates after this render.
        let reveal = reveal.clone();
        cx.defer(move |cx| {
            reveal.update(cx, |reveal, cx| {
                reveal.shown = shown;
                reveal.watched.set(false);
                cx.notify();
            });
        });
    }
    reveal.cached(place).into_any_element()
}

struct Reveal {
    shown: Shown,
    handler: Rc<RefCell<Option<ClickHandler>>>,
    level: Level,
    watched: Cell<bool>,
}

impl Render for Reveal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Shown { face, link } = &self.shown;
        if !self.watched.replace(true) {
            link.watch(cx.entity_id());
        }
        let theme = cx.theme();
        let duration = if theme.animations_enabled(cx) {
            theme.duration(TAB_HOVER.highlight_ms)
        } else {
            Duration::ZERO
        };
        let now = Instant::now();
        self.level.aim(link.over(), now, duration);
        let level = self.level.at(now);
        let running = self.level.running(now);
        if running {
            window.request_animation_frame();
        }

        let place = div().size_full();
        if level <= 0.0 && !running {
            return place;
        }
        let handler = Rc::clone(&self.handler);
        let click: ClickHandler = Rc::new(move |event, window, cx| {
            let handler = handler.borrow().clone();
            if let Some(handler) = handler {
                handler(event, window, cx);
            }
        });
        place
            .opacity(level)
            .child(face.clone().button(Some(click), cx))
    }
}

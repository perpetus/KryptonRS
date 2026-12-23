//! Dragging the quick window by its address.
//!
//! The empty bar is a caption area the system drags by itself, but the address
//! takes clicks and fills most of a small window's bar. A press there that
//! travels past the system's drag distance moves the window instead of opening
//! the field.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, Bounds, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, WeakEntity, Window, canvas, point, px,
};

use crate::{ShellSession, drag_threshold_px};

/// Where the primary button went down on the address, until it is released or
/// has started a move.
#[derive(Clone, Default)]
pub(super) struct WindowDrag(Rc<Cell<Option<Point<Pixels>>>>);

impl WindowDrag {
    /// Covers its parent and watches for the drag without taking the click.
    pub(super) fn area(&self, session: WeakEntity<ShellSession>) -> impl IntoElement + use<> {
        let press = Rc::clone(&self.0);
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| listen(&press, session, bounds, window),
        )
        .absolute()
        .inset_0()
    }
}

fn listen(
    press: &Rc<Cell<Option<Point<Pixels>>>>,
    session: WeakEntity<ShellSession>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let down = Rc::clone(press);
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
        if phase == DispatchPhase::Capture {
            let primary = event.button == MouseButton::Left && bounds.contains(&event.position);
            down.set(primary.then_some(event.position));
        }
    });
    let up = Rc::clone(press);
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
        if phase == DispatchPhase::Capture {
            up.set(None);
        }
    });
    let moving = Rc::clone(press);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let Some(start) = moving.get() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            moving.set(None);
            return;
        }
        if !past_threshold(event.position - start, window, cx) {
            return;
        }
        moving.set(None);
        if let Some(session) = session.upgrade() {
            let host = Rc::clone(session.read(cx).host());
            host.start_window_move();
            cancel_press(window, cx);
        }
    });
}

fn past_threshold(travel: Point<Pixels>, window: &Window, cx: &App) -> bool {
    let (dx, dy) = drag_threshold_px(cx);
    let scale = window.scale_factor();
    f32::from(travel.x).abs() * scale >= dx || f32::from(travel.y).abs() * scale >= dy
}

/// The system's move loop keeps the button's release, so the pressed element is
/// let go here, off to the side where it can't count as a click.
fn cancel_press(window: &Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        let outside = MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(-1.0), px(-1.0)),
            click_count: 1,
            ..Default::default()
        };
        window.dispatch_event(PlatformInput::MouseUp(outside), cx);
    });
}

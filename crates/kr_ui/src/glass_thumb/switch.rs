//! A switch's track and glass thumb, which the pointer can drag across.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, DispatchPhase, ElementId, Entity, MouseButton, MouseMoveEvent, Pixels,
    Render, Rgba, Window, canvas, prelude::*,
};

use super::{
    Grip, LastPicture, Parts, centred, clock, image::Capsule, lens, paint, pixels_of, whole,
};
use crate::{
    spring::{Clock, Spring},
    tokens::glass_controls::{
        DRAG_THRESHOLD, SWITCH_ASPECT, SWITCH_OVERSHOOT, SWITCH_THUMB, TRAVEL_SPRING,
    },
};

/// The resting thumb's sides over the track's height.
const REST_WIDTH: f32 = SWITCH_THUMB.width * SWITCH_THUMB.rest_scale / SWITCH_THUMB.track_height;
const REST_HEIGHT: f32 = SWITCH_THUMB.height * SWITCH_THUMB.rest_scale / SWITCH_THUMB.track_height;
/// Closest a colour or a position comes to its target before it is there.
const SETTLED: f32 = 0.002;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SwitchColors {
    pub off: Rgba,
    pub on: Rgba,
    pub thumb: Rgba,
}

/// The switch's moving part. The control around it passes the pointer on.
#[derive(Clone)]
pub(crate) struct GlassSwitch(Entity<SwitchView>);

impl GlassSwitch {
    /// The part that `id` keeps between draws, showing `checked`.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        checked: bool,
        height: Pixels,
        colors: SwitchColors,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let clock = clock(cx);
        // The view apart from the keyed state around it, whose changes redraw
        // the view it is used in.
        let state = window.use_keyed_state(id, cx, |_, cx| {
            Self(cx.new(|_| SwitchView {
                checked,
                height,
                colors,
                position: Spring::rest(ratio_of(checked), clock.now),
                on: Spring::rest(ratio_of(checked), clock.now),
                grip: Grip::rest(&SWITCH_THUMB, clock),
                press: None,
                dragged: false,
                last: LastPicture::default(),
            }))
        });
        let part = state.read(cx).clone();
        part.0.update(cx, |view, _| {
            view.height = height;
            view.colors = colors;
            view.checked = checked;
            if view.press.is_none() {
                view.settle(clock);
            }
        });
        part
    }

    pub(crate) fn width(height: Pixels) -> Pixels {
        (height * SWITCH_ASPECT).round()
    }

    pub(crate) fn view(&self) -> impl IntoElement + use<> {
        self.0.clone()
    }

    /// The pointer took hold at `x`.
    pub(crate) fn press(&self, x: Pixels, cx: &mut App) {
        let clock = clock(cx);
        self.0.update(cx, |view, cx| {
            view.dragged = false;
            view.press = Some(x);
            view.grip.hold(true, &SWITCH_THUMB, clock);
            cx.notify();
        });
    }

    /// The pointer let go. Returns the side that a drag ended on.
    pub(crate) fn release(&self, cx: &mut App) -> Option<bool> {
        let clock = clock(cx);
        self.0.update(cx, |view, cx| view.release(clock, cx))
    }

    /// Whether the last press was a drag, whose click means nothing more.
    pub(crate) fn dragged(&self, cx: &App) -> bool {
        self.0.read(cx).dragged
    }
}

pub(crate) struct SwitchView {
    checked: bool,
    height: Pixels,
    colors: SwitchColors,
    /// The thumb's place, from off at 0 to on at 1.
    position: Spring,
    /// The track's colour, likewise.
    on: Spring,
    grip: Grip,
    /// Where the pointer took hold.
    press: Option<Pixels>,
    dragged: bool,
    last: LastPicture,
}

const fn ratio_of(checked: bool) -> f32 {
    if checked { 1.0 } else { 0.0 }
}

impl SwitchView {
    /// Heads for the side the switch is on.
    fn settle(&mut self, clock: Clock) {
        let target = ratio_of(self.checked);
        self.position.retarget(target, TRAVEL_SPRING, clock);
        self.on.retarget(target, TRAVEL_SPRING, clock);
    }

    fn drag(&mut self, x: Pixels, clock: Clock) {
        let Some(from) = self.press else {
            return;
        };
        let moved = x - from;
        self.dragged = moved.abs() > DRAG_THRESHOLD;
        let (thumb, inset) = resting_thumb(f32::from(self.height));
        let travel = f32::from(GlassSwitch::width(self.height)) - thumb.0 - 2.0 * inset;
        let ratio = ratio_of(self.checked) + f32::from(moved) / travel.max(1.0);
        let within = ratio.clamp(0.0, 1.0);
        let place = within + (ratio - within) / SWITCH_OVERSHOOT;
        self.position.retarget(place, TRAVEL_SPRING, clock);
        self.on
            .retarget(ratio_of(place > 0.5), TRAVEL_SPRING, clock);
    }

    fn release(&mut self, clock: Clock, cx: &mut Context<Self>) -> Option<bool> {
        self.press.take()?;
        let side = self.on.target() > 0.5;
        self.grip.hold(false, &SWITCH_THUMB, clock);
        self.settle(clock);
        cx.notify();
        self.dragged.then_some(side)
    }

    fn moving(&self, clock: Clock) -> bool {
        self.grip.moving(clock)
            || self.position.moving(clock.now, SETTLED)
            || self.on.moving(clock.now, SETTLED)
    }

    fn parts(&self, clock: Clock) -> SwitchParts {
        let at = |spring: &Spring| {
            if spring.moving(clock.now, SETTLED) {
                spring.value(clock.now)
            } else {
                spring.target()
            }
        };
        let on = at(&self.on).clamp(0.0, 1.0);
        let (from, to) = (self.colors.off, self.colors.on);
        let blend = |from: f32, to: f32| (to - from).mul_add(on, from);
        SwitchParts {
            height: self.height,
            position: at(&self.position),
            track: Rgba {
                r: blend(from.r, to.r),
                g: blend(from.g, to.g),
                b: blend(from.b, to.b),
                a: blend(from.a, to.a),
            },
            thumb: self.colors.thumb,
        }
    }
}

impl Render for SwitchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clock = clock(cx);
        if self.moving(clock) {
            window.request_animation_frame();
        }
        let look = self.parts(clock);
        let pose = self.grip.pose(clock);
        let last = Rc::clone(&self.last);
        let held = self.press.is_some().then(|| cx.entity());
        canvas(
            |_, _, _| {},
            move |area, (), window, _| {
                if let Some(view) = held {
                    follow(view, window);
                }
                let (origin, parts) = look.place(area, window.scale_factor());
                let glass = (&SWITCH_THUMB, &*lens::SWITCH_LENS);
                paint(&parts, pose, glass, origin, &last, window);
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Follows a held thumb anywhere in the window, as pointer capture does.
fn follow(view: Entity<SwitchView>, window: &mut Window) {
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let clock = clock(cx);
        view.update(cx, |view, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                view.drag(event.position.x, clock);
                cx.notify();
            } else {
                // The release went somewhere else; the switch stays as it was.
                view.release(clock, cx);
            }
        });
    });
}

/// The resting thumb on a track `height` high, and the space around it.
fn resting_thumb(height: f32) -> ((f32, f32), f32) {
    let track = height.round();
    let thumb_height = centred(height * REST_HEIGHT, track);
    (
        ((height * REST_WIDTH).round(), thumb_height),
        (track - thumb_height) / 2.0,
    )
}

#[derive(Clone, Copy, Debug)]
struct SwitchParts {
    height: Pixels,
    position: f32,
    track: Rgba,
    thumb: Rgba,
}

impl SwitchParts {
    fn place(&self, area: Bounds<Pixels>, scale: f32) -> (gpui::Point<Pixels>, Parts) {
        let (origin, width, _) = pixels_of(area, scale);
        let height = whole(self.height, scale);
        let ((thumb_width, thumb_height), inset) = resting_thumb(f32::from(self.height) * scale);
        let travel = 2.0f32.mul_add(-inset, width - thumb_width);
        let parts = Parts {
            track: Capsule::new(0.0, 0.0, width, height),
            track_color: self.track,
            fill: None,
            thumb: Capsule::new(
                travel.mul_add(self.position, inset),
                inset,
                thumb_width,
                thumb_height,
            ),
            thumb_color: self.thumb,
        };
        (origin, parts)
    }
}

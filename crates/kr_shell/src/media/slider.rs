use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, Bounds, DispatchPhase, HitboxBehavior, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Rgba, Role,
    WeakEntity, Window, canvas, div,
};
use kr_core::{core::ids::MediaId, presentation::library::media::media_time};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, GlassSlider, tokens::library::MEDIA_CONTROLS};

use crate::ShellSession;

#[derive(Clone, Default)]
pub(super) struct Scrub(Rc<Cell<Option<f64>>>, Rc<Cell<Option<KeyboardSeek>>>);

#[derive(Clone, Copy)]
struct KeyboardSeek {
    reported: f64,
    target: f64,
}

impl Scrub {
    pub(super) fn read(&self, position: f64) -> f64 {
        self.0.get().unwrap_or(position)
    }
}

#[derive(IntoElement)]
pub(super) struct MediaSlider {
    pub id: MediaId,
    pub session: WeakEntity<ShellSession>,
    pub scrub: Scrub,
    pub position: f64,
    pub duration: f64,
    pub enabled: bool,
    pub interactive: bool,
    pub rtl: bool,
    pub fill: Rgba,
}

fn keyboard_target(key: &str, current: f64, duration: f64, rtl: bool) -> Option<f64> {
    // RangeBase defaults and Slider::Step. Horizontal arrows follow
    // flow direction. Up and Down are independent of it.
    const SMALL_CHANGE: f64 = 0.1;
    const LARGE_CHANGE: f64 = 1.0;
    let (step, forward) = match key {
        "left" => (SMALL_CHANGE, rtl),
        "right" => (SMALL_CHANGE, !rtl),
        "up" => (SMALL_CHANGE, true),
        "down" => (SMALL_CHANGE, false),
        "pageup" => (LARGE_CHANGE, true),
        "pagedown" => (LARGE_CHANGE, false),
        "home" => return Some(0.0),
        "end" => return Some(duration),
        _ => return None,
    };
    let steps = current / step;
    let target = if !forward
        && (current - duration).abs() < f64::EPSILON
        && (steps - steps.round()).abs() >= f64::EPSILON
    {
        steps.floor() * step
    } else {
        (steps + if forward { 1.0 } else { -1.0 }).round() * step
    };
    Some(target.clamp(0.0, duration))
}

/// `inset` is how far the thumb's centre stays from either end.
fn position_at(bounds: Bounds<Pixels>, inset: Pixels, x: Pixels, duration: f64) -> f64 {
    let width = f64::from(f32::from(bounds.size.width - inset * 2.0));
    if width <= 0.0 {
        return 0.0;
    }
    let x = f64::from(f32::from(x - bounds.origin.x - inset));
    let value = (x / width).clamp(0.0, 1.0) * duration.max(0.1);
    ((value * 10.0).round() / 10.0).min(duration)
}

pub(super) fn seek(session: &WeakEntity<ShellSession>, id: MediaId, position: f64, cx: &mut App) {
    let session = session.clone();
    cx.defer(move |cx| {
        let Some(session) = session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        if let Some(position) = model.store().media_seek_target(id, position) {
            let browser = Rc::clone(model.browser());
            browser.media_seek(id, position, cx);
        }
    });
}

/// Tells the media deck a drag started or ended, so its dropdown stays open
/// while one runs and schedules its close after (`media_stack.cpp:231-239,
/// 560-571`).
fn scrub_changed(session: &WeakEntity<ShellSession>, active: bool, cx: &mut App) {
    let session = session.clone();
    cx.defer(move |cx| {
        let Some(session) = session.upgrade() else {
            return;
        };
        let deck = session.read(cx).media_deck();
        deck.update(cx, |deck, cx| deck.scrub_changed(active, cx));
    });
}

/// Ends a drag with one seek, on release or when the pointer capture is lost
/// (`media_stack.cpp:230-246`).
fn commit(
    scrub: &Scrub,
    session: &WeakEntity<ShellSession>,
    id: MediaId,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(value) = scrub.0.take() {
        window.release_pointer();
        seek(session, id, value, cx);
        scrub_changed(session, false, cx);
        window.refresh();
    }
}

impl RenderOnce for MediaSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state(("media-slider-focus", self.id.get()), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let theme = cx.theme();
        let t = MEDIA_CONTROLS;
        let value = self.scrub.read(self.position);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "bounded slider ratio is passed to GPUI"
        )]
        let fraction = (value / self.duration.max(0.1)).clamp(0.0, 1.0) as f32;
        let glass = theme.glass_controls().then(|| {
            GlassSlider::new(
                ("media-seek-glass", self.id.get()),
                fraction,
                self.scrub.0.get().is_some(),
                t.progress_height,
                self.fill,
            )
        });
        let inset = if glass.is_some() {
            GlassSlider::thumb_width(t.progress_height) / 2.0
        } else {
            Pixels::ZERO
        };
        let flat = glass.is_none();
        let down = self.scrub.clone();
        let motion = self.scrub.clone();
        let key_scrub = self.scrub.clone();
        let up = self.scrub;
        let session = self.session;
        let key_session = session.clone();
        let reported = self.position;
        let rtl = self.rtl;
        let duration = self.duration;
        let id = self.id;
        let enabled = self.enabled;
        let register = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if !enabled {
                    return;
                }
                let down = down.clone();
                let capture = hitbox.id;
                let bounds = hitbox.bounds;
                let press_session = session.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && e.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        window.capture_pointer(capture);
                        let started = down.0.get().is_none();
                        down.0
                            .set(Some(position_at(bounds, inset, e.position.x, duration)));
                        if started {
                            scrub_changed(&press_session, true, cx);
                        }
                        window.refresh();
                        cx.stop_propagation();
                    }
                });
                // GPUI has no capture-lost event. A lost capture shows up as
                // the next move or the window's exit without the left button
                // held, and commits there.
                let motion = motion.clone();
                let move_session = session.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || motion.0.get().is_none() {
                        return;
                    }
                    if e.pressed_button == Some(MouseButton::Left) {
                        motion
                            .0
                            .set(Some(position_at(bounds, inset, e.position.x, duration)));
                        window.refresh();
                    } else {
                        commit(&motion, &move_session, id, window, cx);
                    }
                });
                let lost = up.clone();
                let lost_session = session.clone();
                window.on_mouse_event(move |e: &MouseExitEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.pressed_button != Some(MouseButton::Left)
                    {
                        commit(&lost, &lost_session, id, window, cx);
                    }
                });
                let up = up.clone();
                let session = session.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        commit(&up, &session, id, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id(("media-seek", id.get()))
            .when(self.interactive, |el| {
                el.role(Role::Slider)
                    .aria_label(t!("media-seek"))
                    .aria_disabled(!enabled)
                    .track_focus(&focus)
                    .tab_stop(enabled)
                    .on_key_down(move |event: &KeyDownEvent, _, cx| {
                        if !enabled || key_scrub.0.get().is_some() {
                            return;
                        }
                        let current = key_scrub
                            .1
                            .get()
                            .filter(|sample| sample.reported.to_bits() == reported.to_bits())
                            .map_or(reported, |sample| sample.target);
                        let Some(target) =
                            keyboard_target(&event.keystroke.key, current, duration, rtl)
                        else {
                            return;
                        };
                        cx.stop_propagation();
                        if target.to_bits() != current.to_bits() {
                            key_scrub.1.set(Some(KeyboardSeek { reported, target }));
                            seek(&key_session, id, target, cx);
                        }
                    })
            })
            .relative()
            .flex_1()
            .min_w_0()
            .mx(t.progress_margin)
            .h(4.0 * t.progress_height)
            .flex()
            .items_center()
            .children(glass)
            .when(flat, |el| {
                el.child(
                    div()
                        .relative()
                        .w_full()
                        .h(t.progress_height)
                        .rounded_full()
                        .bg(theme.palette.pill)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .bg(self.fill)
                                .rounded_full(),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(gpui::relative(fraction))
                                .top(-t.progress_height / 2.0)
                                .ml(-t.progress_height)
                                .size(2.0 * t.progress_height)
                                .rounded_full()
                                .bg(self.fill),
                        ),
                )
            })
            .when(self.interactive, |el| el.child(register))
    }
}

pub(super) fn time_text(seconds: f64) -> gpui::SharedString {
    let time = media_time(seconds);
    if time.hours == 0 {
        t!(
            "media-time-short",
            minutes = time.minutes.to_string(),
            seconds = format!("{:02}", time.seconds)
        )
    } else {
        t!(
            "media-time-hours",
            hours = time.hours.to_string(),
            minutes = format!("{:02}", time.minutes),
            seconds = format!("{:02}", time.seconds)
        )
    }
}

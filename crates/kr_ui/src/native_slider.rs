//! WinUI's default horizontal `Slider`: a four-DIP track, a round thumb with
//! an accent dot, step snapping and the arrow, Home and End keys.
//!
//! With liquid glass on, the track and thumb are a [`GlassSlider`].

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, Bounds, DispatchPhase, ElementId, FocusHandle, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Rgba, Role, SharedString,
    Window, canvas, div, linear_color_stop, linear_gradient, px, relative,
};

use crate::{
    ActiveTheme as _, FocusRing, GlassSlider, keyboard_focused,
    tokens::glass_controls::ROW_SLIDER_TRACK,
    tokens::native_controls::{CONTROL_RADIUS, CONTROL_STROKE, color_picker, focus, slider},
};

type ChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// A slider over `min..=max` that reports values snapped to its step.
#[derive(IntoElement)]
pub struct NativeSlider {
    id: ElementId,
    label: SharedString,
    value: f32,
    range: Range,
    gradient: Option<(Rgba, Rgba)>,
    focus: FocusHandle,
    on_change: Option<ChangeHandler>,
}

#[derive(Clone, Copy)]
struct Range {
    min: f32,
    max: f32,
    step: f32,
}

impl Range {
    fn fraction(self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    fn snap(self, value: f32) -> f32 {
        let steps = ((value - self.min) / self.step).round();
        (self.min + steps * self.step).clamp(self.min, self.max)
    }

    /// The value a key selects. An arrow moves by the default small change of
    /// one, or by the step when that is larger.
    fn key(self, key: &str, value: f32) -> Option<f32> {
        let change = self.step.max(1.0);
        match key {
            "left" | "down" => Some((value - change).max(self.min)),
            "right" | "up" => Some((value + change).min(self.max)),
            "home" => Some(self.min),
            "end" => Some(self.max),
            _ => None,
        }
    }
}

/// The pointer's hold on the thumb.
struct Hold {
    bounds: Cell<Bounds<Pixels>>,
    /// Pointer offset from the thumb's centre while pressed.
    grab: Cell<Option<f32>>,
    hovered: Cell<bool>,
    /// The thumb's width, which bounds its travel.
    thumb: Cell<f32>,
}

impl Default for Hold {
    fn default() -> Self {
        Self {
            bounds: Cell::default(),
            grab: Cell::default(),
            hovered: Cell::default(),
            thumb: Cell::new(slider::THUMB_SIZE),
        }
    }
}

impl Hold {
    /// The value under `x`, keeping the thumb's grab offset.
    fn value(&self, x: Pixels, grab: f32, range: Range) -> Option<f32> {
        let bounds = self.bounds.get();
        let thumb = self.thumb.get();
        let travel = f32::from(bounds.size.width) - thumb;
        (travel > 0.0).then(|| {
            let center = f32::from(x - bounds.origin.x) - grab;
            let fraction = ((center - thumb / 2.0) / travel).clamp(0.0, 1.0);
            range.snap(range.min + fraction * (range.max - range.min))
        })
    }

    /// Where a press at `x` takes the thumb: on it, or centred on the pointer.
    fn grab_at(&self, x: Pixels, fraction: f32) -> f32 {
        let bounds = self.bounds.get();
        let thumb = self.thumb.get();
        let travel = f32::from(bounds.size.width) - thumb;
        let center = fraction * travel + thumb / 2.0;
        let offset = f32::from(x - bounds.origin.x) - center;
        if offset.abs() <= thumb / 2.0 {
            offset
        } else {
            0.0
        }
    }
}

impl NativeSlider {
    /// `label` names the slider for screen readers; `focus` should be a tab
    /// stop its owner keeps.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: f32,
        focus: FocusHandle,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value,
            range: Range {
                min: 0.0,
                max: 100.0,
                step: 1.0,
            },
            gradient: None,
            focus,
            on_change: None,
        }
    }

    /// Sets the value range and step.
    #[must_use]
    pub const fn range(mut self, min: f32, max: f32, step: f32) -> Self {
        self.range = Range { min, max, step };
        self
    }

    /// Draws the colour picker's thicker gradient track instead.
    #[must_use]
    pub const fn gradient(mut self, from: Rgba, to: Rgba) -> Self {
        self.gradient = Some((from, to));
        self
    }

    /// Called with each new value.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// Follows a held thumb anywhere in the window, as pointer capture does.
fn follow(
    hold: &Rc<Hold>,
    current: f32,
    range: Range,
    on_change: &ChangeHandler,
    window: &mut Window,
) {
    let moves = Rc::clone(hold);
    let changed = Rc::clone(on_change);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        let Some(grab) = moves.grab.get().filter(|_| phase == DispatchPhase::Capture) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            moves.grab.set(None);
            window.refresh();
        } else if let Some(value) = moves.value(event.position.x, grab, range)
            && value.to_bits() != current.to_bits()
        {
            changed(value, window, cx);
        }
    });
    let ups = Rc::clone(hold);
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            ups.grab.set(None);
            window.refresh();
        }
    });
}

impl RenderOnce for NativeSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id.clone(), "native-slider"), cx, |_, _| {
            Rc::<Hold>::default()
        });
        let hold = Rc::clone(state.read(cx));
        let theme = cx.theme();
        let appearance = theme.appearance;
        let range = self.range;
        let value = self.value;
        let fraction = range.fraction(value);
        let accent = theme.accent;
        let look = theme.look.style().zip(theme.look_colors());
        let glass = (theme.glass_controls() && self.gradient.is_none()).then(|| {
            let slider = GlassSlider::new(
                (self.id.clone(), "native-slider-glass"),
                fraction,
                hold.grab.get().is_some(),
                ROW_SLIDER_TRACK,
                accent,
            );
            match look {
                Some((_, colors)) => slider.colors(colors.track.rest, colors.thumb),
                None => slider,
            }
        });
        hold.thumb.set(if glass.is_some() {
            f32::from(GlassSlider::thumb_width(ROW_SLIDER_TRACK))
        } else {
            slider::THUMB_SIZE
        });
        let flat = glass.is_none();
        let (track_height, track_radius) = if self.gradient.is_some() {
            (color_picker::TRACK_HEIGHT, color_picker::TRACK_RADIUS)
        } else {
            let height = look.map_or(slider::TRACK_HEIGHT, |(style, _)| style.slider.track);
            (height, height / 2.0)
        };
        let track_fill = look.map_or_else(
            || slider::TRACK.get(appearance),
            |(_, colors)| colors.track.rest,
        );
        let track = div()
            .absolute()
            .left_0()
            .right_0()
            .top((slider::HEIGHT - track_height) / 2.0)
            .h(track_height)
            .rounded(track_radius)
            .map(|track| match self.gradient {
                Some((from, to)) => track.bg(linear_gradient(
                    90.0,
                    linear_color_stop(from, 0.0),
                    linear_color_stop(to, 1.0),
                )),
                None => track.bg(track_fill).child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded(track_radius)
                        .bg(accent),
                ),
            });
        let (dot, dot_fill) = if self.gradient.is_some() {
            (
                color_picker::SLIDER_DOT,
                color_picker::DOT_FILL.get(appearance),
            )
        } else if hold.grab.get().is_some() {
            (slider::DOT_PRESSED, accent)
        } else if hold.hovered.get() {
            (slider::DOT_HOVER, accent)
        } else {
            (slider::DOT, accent)
        };
        let outer = slider::THUMB_SIZE + 2.0 * slider::THUMB_OVERHANG;
        let hover = Rc::clone(&hold);
        let thumb = div()
            .id((self.id.clone(), "thumb"))
            .absolute()
            .left(relative(fraction))
            .rounded_full()
            .map(|thumb| match look {
                Some((style, colors)) => {
                    let (width, height) = (style.slider.thumb_width, style.slider.thumb_height);
                    // The thumb's centre travels as far as Krypton's does.
                    let lead = slider::THUMB_SIZE * (fraction - 0.5);
                    thumb
                        .top((slider::HEIGHT - height) / 2.0)
                        .ml(px(-lead) - width / 2.0)
                        .w(width)
                        .h(height)
                        .bg(colors.thumb)
                        .map(|thumb| {
                            if colors.button.accent_on_hover {
                                thumb.border_1().border_color(colors.button.border)
                            } else {
                                thumb.shadow_sm()
                            }
                        })
                }
                None => thumb
                    .top((slider::HEIGHT - px(outer)) / 2.0)
                    .ml(px(-fraction * slider::THUMB_SIZE - slider::THUMB_OVERHANG))
                    .size(px(outer))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(CONTROL_STROKE.get(appearance))
                    .bg(slider::THUMB.get(appearance))
                    .child(div().size(dot).rounded_full().bg(dot_fill)),
            })
            .on_hover(move |over, window, _| {
                hover.hovered.set(*over);
                window.refresh();
            });

        let measured = Rc::clone(&hold);
        let followed = Rc::clone(&hold);
        let on_follow = self.on_change.clone();
        let on_press = self.on_change.clone();
        let on_key = self.on_change;
        let ring = keyboard_focused(&self.focus, window);
        div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(f64::from(range.min))
            .aria_max_numeric_value(f64::from(range.max))
            .aria_numeric_value_step(f64::from(range.step))
            .track_focus(&self.focus)
            .relative()
            .flex_none()
            .w_full()
            .h(slider::HEIGHT)
            .children(glass)
            .when(flat, |control| control.child(track).child(thumb))
            .child(
                canvas(
                    move |bounds, _, _| measured.bounds.set(bounds),
                    move |_, (), window, _| {
                        if followed.grab.get().is_some()
                            && let Some(on_change) = &on_follow
                        {
                            follow(&followed, value, range, on_change, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(ring, |control| {
                control.child(
                    FocusRing::new(CONTROL_RADIUS).margin(focus::SLIDER_MARGIN, Pixels::ZERO),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    let grab = hold.grab_at(event.position.x, fraction);
                    hold.grab.set(Some(grab));
                    window.refresh();
                    if let Some(next) = hold.value(event.position.x, grab, range)
                        && next.to_bits() != value.to_bits()
                        && let Some(on_change) = &on_press
                    {
                        on_change(next, window, cx);
                    }
                },
            )
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(next) = range.key(&event.keystroke.key, value) else {
                    return;
                };
                cx.stop_propagation();
                if next.to_bits() != value.to_bits()
                    && let Some(on_change) = &on_key
                {
                    on_change(next, window, cx);
                }
            })
    }
}

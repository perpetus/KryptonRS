//! Reusable horizontal scrub slider (ported from `media_slider.hpp:9-29`).
//!
//! Matches KryptonUI's `SetMediaSliderResources` proportions (`track = height`,
//! `thumb = 2 * height`, `hit_target = 4 * height`) while allowing Settings and
//! Theme Editor controls to override track/fill/thumb colours and height.
//!
//! With liquid glass on, the track and thumb are a [`GlassSlider`].

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, DispatchPhase, ElementId, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Rgba, Role, SharedString, Window, canvas,
    div, px,
};

use crate::tokens::glass_controls::{COMPACT_SLIDER_HEIGHT, COMPACT_SLIDER_TRACK};
use crate::tokens::library::MEDIA_CONTROLS;
use crate::{ActiveTheme as _, GlassSlider};

/// Callback invoked whenever the user scrubs or steps the slider (`0.0..=1.0`).
type SliderChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// Horizontal scrub slider element (`media_slider.hpp`).
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    label: SharedString,
    value: f32,
    track_height: Pixels,
    track_color: Option<Rgba>,
    fill_color: Option<Rgba>,
    thumb_color: Option<Rgba>,
    enabled: bool,
    on_change: Option<SliderChangeHandler>,
}

impl Slider {
    /// Creates a slider with a stable `id`, screen-reader `label`, and
    /// normalized `value` clamped to `0.0..=1.0`.
    #[must_use]
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f32) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.clamp(0.0, 1.0),
            track_height: MEDIA_CONTROLS.progress_height,
            track_color: None,
            fill_color: None,
            thumb_color: None,
            enabled: true,
            on_change: None,
        }
    }

    /// Sets the track bar thickness in DIPs (thumb is `2×`, hit height is `4×`,
    /// matching `media_slider.hpp:16-24`).
    #[must_use]
    pub fn track_height(mut self, height: Pixels) -> Self {
        self.track_height = height;
        self
    }

    /// Overrides the unfilled track colour (defaults to `theme.palette.pill`).
    #[must_use]
    pub fn track_color(mut self, color: Rgba) -> Self {
        self.track_color = Some(color);
        self
    }

    /// Overrides the filled progress colour (defaults to `theme.accent`).
    #[must_use]
    pub fn fill_color(mut self, color: Rgba) -> Self {
        self.fill_color = Some(color);
        self
    }

    /// Overrides the thumb colour (defaults to `fill_color`).
    #[must_use]
    pub fn thumb_color(mut self, color: Rgba) -> Self {
        self.thumb_color = Some(color);
        self
    }

    /// Enables or disables scrubbing.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Called with the updated normalized value (`0.0..=1.0`) on pointer press
    /// and drag.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

#[derive(Default)]
struct SliderDragState {
    dragging: Cell<bool>,
    bounds: Cell<Option<Bounds<Pixels>>>,
    /// How far the thumb's centre stays from either end.
    inset: Cell<Pixels>,
}

impl SliderDragState {
    fn value_for_x(&self, x: Pixels) -> Option<f32> {
        let bounds = self.bounds.get()?;
        let inset = self.inset.get();
        let width: f32 = (bounds.size.width - inset * 2.0).into();
        if width <= 0.0 {
            return None;
        }
        let rel: f32 = (x - bounds.origin.x - inset).into();
        Some((rel / width).clamp(0.0, 1.0))
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let track_color = self.track_color.unwrap_or(theme.palette.pill);
        let fill_color = self.fill_color.unwrap_or(theme.accent);
        let thumb_color = self.thumb_color.unwrap_or(fill_color);

        let track_h = self.track_height;
        let thumb_size = track_h * 2.0;
        let glass = theme.glass_controls();
        let hit_h = if glass {
            COMPACT_SLIDER_HEIGHT
        } else {
            track_h * 4.0
        };
        let track_radius = track_h * 0.5;
        let thumb_radius = thumb_size * 0.5;
        let value = self.value;

        let drag_entity = window.use_keyed_state((self.id.clone(), "slider-drag"), cx, |_, _| {
            Rc::new(SliderDragState::default())
        });
        let drag = drag_entity.read(cx).clone();
        let glass = glass.then(|| {
            let id = (self.id.clone(), "slider-glass");
            drag.inset
                .set(GlassSlider::thumb_width(COMPACT_SLIDER_TRACK) / 2.0);
            GlassSlider::new(
                id,
                value,
                drag.dragging.get(),
                COMPACT_SLIDER_TRACK,
                fill_color,
            )
        });
        if glass.is_none() {
            drag.inset.set(Pixels::ZERO);
        }
        let flat = glass.is_none();

        let drag_measure = drag.clone();
        let drag_down = drag.clone();
        let drag_paint = drag;

        let on_down = self.on_change.clone();
        let on_move = self.on_change;
        let enabled = self.enabled;

        div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.label)
            .relative()
            .w_full()
            .h(hit_h)
            .flex()
            .items_center()
            .when(enabled, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        drag_down.dragging.set(true);
                        window.refresh();
                        if let Some(next) = drag_down.value_for_x(event.position.x)
                            && let Some(handler) = &on_down
                        {
                            handler(next, window, cx);
                        }
                    },
                )
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        drag_measure.bounds.set(Some(bounds));
                    },
                    move |bounds, (), window, _| {
                        if enabled && drag_paint.dragging.get() && window.is_window_active() {
                            let drag_move = drag_paint.clone();
                            let on_move = on_move.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase != DispatchPhase::Capture || !drag_move.dragging.get()
                                    {
                                        return;
                                    }
                                    if !event.dragging() {
                                        drag_move.dragging.set(false);
                                        window.refresh();
                                        return;
                                    }
                                    if let Some(next) = drag_move.value_for_x(event.position.x)
                                        && let Some(handler) = &on_move
                                    {
                                        handler(next, window, cx);
                                    }
                                },
                            );
                            let drag_up = drag_paint;
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                                if phase == DispatchPhase::Capture
                                    && event.button == MouseButton::Left
                                    && drag_up.dragging.get()
                                {
                                    drag_up.dragging.set(false);
                                    window.refresh();
                                }
                            });
                        } else if !enabled || !window.is_window_active() {
                            drag_paint.dragging.set(false);
                        }
                        let w: f32 = bounds.size.width.into();
                        if w <= 0.0 || !flat {
                            return;
                        }
                        let center_y = bounds.origin.y + bounds.size.height * 0.5;
                        let track_top = center_y - track_h * 0.5;
                        let fill_w = px((w * value).clamp(0.0, w));
                        let thumb_x =
                            bounds.origin.x + px((w * value).clamp(0.0, w)) - thumb_size * 0.5;
                        let thumb_y = center_y - thumb_size * 0.5;

                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    gpui::point(bounds.origin.x, track_top),
                                    gpui::size(bounds.size.width, track_h),
                                ),
                                track_color,
                            )
                            .corner_radii(track_radius),
                        );

                        if fill_w > px(0.0) {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(
                                        gpui::point(bounds.origin.x, track_top),
                                        gpui::size(fill_w, track_h),
                                    ),
                                    fill_color,
                                )
                                .corner_radii(track_radius),
                            );
                        }

                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    gpui::point(thumb_x, thumb_y),
                                    gpui::size(thumb_size, thumb_size),
                                ),
                                thumb_color,
                            )
                            .corner_radii(thumb_radius),
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(glass)
    }
}

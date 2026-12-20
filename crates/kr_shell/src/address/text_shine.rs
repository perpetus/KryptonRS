//! Lifecycle of the glyph-only address shine. Both presentation paths read
//! the same sweep clock, which outlives the loading line's exit.
use std::{
    cell::Cell,
    rc::Rc,
    sync::Once,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Bounds, CompositionSurfaceId, CompositorTextShine, Context, DynamicTexture,
    Entity, IntoElement, Pixels, Rgba, SharedString, Window, canvas, div, prelude::*,
};
use kr_ui::{
    FadeText, composition_layer::CompositionLayer, compositor_shine::address_text_shine_style,
};

use super::{progress::AddressProgressState, text_shine_raster::ShineRaster};

#[derive(Clone, Copy)]
pub(super) struct ShineClock {
    start: Instant,
    period: Duration,
    end: Option<Instant>,
    pub(super) rtl: bool,
}

impl ShineClock {
    pub(super) const fn new(start: Instant, period: Duration, rtl: bool) -> Self {
        Self {
            start,
            period,
            end: None,
            rtl,
        }
    }

    pub(super) fn finish(&mut self, now: Instant) {
        if self.end.is_none() && !self.period.is_zero() {
            let phase = self.phase(now);
            self.end = Some(
                now + self
                    .period
                    .mul_f32(1.0 - phase)
                    .max(Duration::from_millis(1)),
            );
        }
    }

    pub(super) fn active_at(self, now: Instant) -> bool {
        !self.period.is_zero() && self.end.is_none_or(|end| now < end)
    }

    fn phase(self, now: Instant) -> f32 {
        let period = self.period.as_secs_f32();
        (now.saturating_duration_since(self.start).as_secs_f32() % period) / period
    }
}

struct RetainedSweep {
    start: Instant,
    style: CompositorTextShine,
    scale: f32,
    finishing: bool,
}

#[derive(Default)]
struct ShineState {
    surface: Option<CompositionSurfaceId>,
    retained: Option<RetainedSweep>,
    failed: bool,
    raster: ShineRaster,
    fallback: Option<(Bounds<Pixels>, DynamicTexture)>,
    field: Rc<Cell<Option<Bounds<Pixels>>>>,
    text: Rc<Cell<Option<Bounds<Pixels>>>>,
    pending: bool,
    completed: Option<Instant>,
}

impl ShineState {
    fn ensure_surface(&mut self, window: &Window, cx: &Context<Self>) {
        if self.surface.is_some() || self.failed {
            return;
        }
        let Some(composition) = window.window_composition() else {
            return;
        };
        let surface = match composition.create_gpui_surface(None) {
            Ok(surface) => surface.id(),
            Err(error) => {
                self.failed = true;
                report(&error);
                return;
            }
        };
        self.surface = Some(surface);
        let handle = window.window_handle();
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                drop(handle.update(cx, |_, window, _| {
                    if let Some(composition) = window.window_composition() {
                        drop(composition.remove_surface(surface));
                    }
                }));
            });
        })
        .detach();
    }

    fn update_shine(
        &mut self,
        clock: Option<ShineClock>,
        text: &FadeText,
        foreground: Rgba,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending = false;
        let Some((clock, style)) = clock
            .filter(|clock| self.completed != Some(clock.start))
            .zip(self.text.get().zip(self.field.get()))
            .and_then(|(clock, (text_bounds, field_bounds))| {
                if text_bounds.size.width <= Pixels::ZERO || text_bounds.size.height <= Pixels::ZERO
                {
                    return None;
                }
                address_text_shine_style(
                    text_bounds,
                    field_bounds,
                    foreground,
                    clock.rtl,
                    clock.period,
                )
                .map(|style| (clock, style))
            })
        else {
            self.stop(window, cx);
            return;
        };

        self.ensure_surface(window, cx);
        if !self.failed
            && let Some((composition, surface)) = window.window_composition().zip(self.surface)
        {
            let scale = window.scale_factor();
            let restart = self
                .retained
                .as_ref()
                .is_none_or(|run| run.start != clock.start);
            let reposition = self
                .retained
                .as_ref()
                .is_some_and(|run| run.style != style || run.scale.to_bits() != scale.to_bits());
            if (restart || reposition)
                && let Err(error) = composition.play_text_shine(surface, style, restart)
            {
                report(&error);
                drop(composition.stop_text_shine(surface));
                self.retained = None;
                self.failed = true;
            } else {
                self.fallback = None;
                if restart {
                    self.retained = Some(RetainedSweep {
                        start: clock.start,
                        style,
                        scale,
                        finishing: false,
                    });
                    cx.notify();
                }
                if let Some(run) = self.retained.as_mut() {
                    run.style = style;
                    run.scale = scale;
                    if clock.end.is_some() && !run.finishing {
                        match composition.finish_text_shine(surface) {
                            Ok(finished) => {
                                run.finishing = true;
                                cx.spawn_in(window, async move |weak, cx| {
                                    if finished.await.is_ok() {
                                        drop(cx.update(|window, cx| {
                                            drop(weak.update(cx, |state, cx| {
                                                if state
                                                    .retained
                                                    .as_ref()
                                                    .is_some_and(|run| run.start == clock.start)
                                                {
                                                    state.completed = Some(clock.start);
                                                    state.stop(window, cx);
                                                }
                                            }));
                                        }));
                                    }
                                })
                                .detach();
                            }
                            Err(error) => {
                                report(&error);
                                drop(composition.stop_text_shine(surface));
                                self.retained = None;
                                self.failed = true;
                            }
                        }
                    }
                }
                if !self.failed {
                    return;
                }
            }
        }

        let now = Instant::now();
        if !clock.active_at(now) {
            self.stop(window, cx);
            return;
        }
        match self.raster.draw(text, style, clock.phase(now), window) {
            Ok(texture) => {
                self.fallback = Some((style.text_bounds, texture));
                cx.notify();
            }
            Err(error) => {
                report(&error);
                self.completed = Some(clock.start);
                self.stop(window, cx);
            }
        }
    }

    fn stop(&mut self, window: &Window, cx: &mut Context<Self>) {
        let retained = self.retained.take().is_some();
        let raster = self.fallback.take().is_some();
        if retained
            && let Some((composition, surface)) = window.window_composition().zip(self.surface)
        {
            drop(composition.stop_text_shine(surface));
        }
        if retained || raster {
            cx.notify();
        }
    }
}

fn report(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| log::warn!("address: text shine backend unavailable: {error}"));
}

/// Text and geometry shared by the normal label and its loading effect.
pub(crate) struct ShineText {
    pub(crate) normal: FadeText,
    pub(crate) muted: FadeText,
    pub(crate) foreground: Rgba,
    pub(crate) line_height: Pixels,
}

/// Returns the text element plus the field's layout probe. When idle, paints
/// the original text without a composited overlay or an animation request.
pub(crate) fn render(
    progress: &Entity<AddressProgressState>,
    id: SharedString,
    text: ShineText,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, AnyElement) {
    let ShineText {
        normal,
        muted,
        foreground,
        line_height,
    } = text;
    let clock = progress.read(cx).text_shine_clock();
    let state = window.use_keyed_state(id, cx, |_, _| ShineState::default());
    let current = state.read(cx);
    let active = current.retained.is_some() || current.fallback.is_some();
    if clock.is_none() && !active {
        return (
            normal.into_any_element(),
            div().absolute().into_any_element(),
        );
    }
    let field_bounds = Rc::clone(&current.field);
    let text_bounds = Rc::clone(&current.text);
    let surface = current.surface;
    let raster = current.fallback;
    let on_compositor = current.retained.is_some();
    let should_schedule =
        !current.pending && clock.is_none_or(|clock| current.completed != Some(clock.start));
    if should_schedule {
        state.update(cx, |state, _| state.pending = true);
        let weak = state.downgrade();
        let progress = progress.downgrade();
        let mask = muted.clone();
        let scheduled = clock.map(|clock| clock.start);
        window.on_next_frame(move |window, cx| {
            let clock = progress
                .upgrade()
                .and_then(|progress| progress.read(cx).text_shine_clock());
            drop(weak.update(cx, |state, cx| {
                if clock.is_none() || clock.map(|clock| clock.start) == scheduled {
                    state.update_shine(clock, &mask, foreground, window, cx);
                } else {
                    state.pending = false;
                    state.stop(window, cx);
                    cx.notify();
                }
            }));
        });
    }

    let text = if active { muted } else { normal };
    let rendered_text = if let Some(surface) = surface.filter(|_| on_compositor) {
        CompositionLayer::new(text, surface).into_any_element()
    } else {
        text.into_any_element()
    };
    let line = div()
        .relative()
        .w_full()
        .h(line_height)
        .child(rendered_text)
        .child(
            canvas(
                move |bounds, _, _| text_bounds.set(Some(bounds)),
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .when_some(raster, |element, (bounds, texture)| {
            element.child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        drop(window.paint_dynamic_texture(bounds, texture));
                    },
                )
                .absolute()
                .inset_0(),
            )
        });
    let field_probe = canvas(
        move |bounds, _, _| field_bounds.set(Some(bounds)),
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    (line.into_any_element(), field_probe.into_any_element())
}

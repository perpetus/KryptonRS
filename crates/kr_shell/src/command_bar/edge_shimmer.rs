//! One sweep per command-bar opening. The compositor owns the sweep when
//! available. The fallback uploads a reusable raster of the same edge lights.
use std::{
    sync::Once,
    time::{Duration, Instant},
};

use gpui::{
    Bounds, CompositionSurfaceId, Context, DynamicTexture, IntoElement, Pixels, Task, Window,
    canvas, prelude::*, px,
};
use kr_ui::{
    ActiveTheme as _, compositor_edge_shimmer::command_bar_edge_shimmer_style,
    tokens::search::OVERLAY,
};

use super::{edge_shimmer_raster::EdgeRaster, geometry::CommandBarGeometry, view::CommandBarView};

const FALLBACK_INTERVAL: Duration = Duration::from_millis(33);

#[derive(Default)]
pub(super) struct EdgeShimmer {
    generation: u64,
    run: Option<Sweep>,
    raster: EdgeRaster,
    frame: Option<(Bounds<Pixels>, DynamicTexture)>,
    next_sample: Option<Task<()>>,
}

struct Sweep {
    start: Instant,
    duration: Duration,
    surface: Option<CompositionSurfaceId>,
}

impl EdgeShimmer {
    pub(super) fn start(
        &mut self,
        surface: Option<CompositionSurfaceId>,
        geometry: CommandBarGeometry,
        window: &Window,
        cx: &Context<CommandBarView>,
    ) {
        let scale = cx.theme().customization.motion_speed.scale();
        let duration = Duration::from_secs_f32(OVERLAY.shimmer_duration_ms * scale / 1000.0);
        if duration.is_zero() {
            return;
        }
        let (bounds, radius) = placement(geometry);
        let surface = surface.filter(|surface| {
            let Some(composition) = window.window_composition() else {
                return false;
            };
            composition
                .play_edge_shimmer(
                    *surface,
                    bounds,
                    radius,
                    &command_bar_edge_shimmer_style(),
                    duration,
                )
                .inspect_err(|error| report_fallback(error))
                .is_ok()
        });
        self.run = Some(Sweep {
            start: Instant::now(),
            duration,
            surface,
        });
        if surface.is_none() {
            report_fallback(&"no retained layer for edge shimmer");
            self.schedule_sample(window, cx);
        }
    }

    pub(super) fn place(
        &mut self,
        geometry: CommandBarGeometry,
        window: &Window,
        cx: &Context<CommandBarView>,
    ) {
        let Some(run) = self.run.as_mut() else { return };
        let Some(surface) = run.surface else { return };
        if run.start.elapsed() >= run.duration {
            return;
        }
        let (bounds, radius) = placement(geometry);
        if let Some(composition) = window.window_composition() {
            match composition.place_edge_shimmer(surface, bounds, radius) {
                Ok(()) => return,
                Err(error) => report_fallback(&error),
            }
            drop(composition.stop_edge_shimmer(surface));
        }
        run.surface = None;
        report_fallback(&"retained edge shimmer layer was lost");
        self.schedule_sample(window, cx);
    }

    pub(super) fn stop(&mut self, window: &Window) {
        self.generation = self.generation.wrapping_add(1);
        self.next_sample = None;
        let surface = self.run.take().and_then(|run| run.surface);
        if let Some((composition, surface)) = window.window_composition().zip(surface) {
            drop(composition.stop_edge_shimmer(surface));
        }
        self.frame = None;
    }

    fn schedule_sample(&mut self, window: &Window, cx: &Context<CommandBarView>) {
        let Some(run) = &self.run else { return };
        let delay = FALLBACK_INTERVAL.min(run.duration.saturating_sub(run.start.elapsed()));
        let handle = window.window_handle();
        let generation = self.generation;
        self.next_sample = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(handle.update(cx, |_, window, cx| {
                drop(weak.update(cx, |view, cx| {
                    view.advance_edge_shimmer(generation, window, cx);
                }));
            }));
        }));
    }

    pub(super) fn advance(
        &mut self,
        generation: u64,
        geometry: CommandBarGeometry,
        window: &mut Window,
        cx: &mut Context<CommandBarView>,
    ) {
        if generation != self.generation {
            return;
        }
        let Some(run) = self.run.as_ref() else { return };
        let elapsed = run.start.elapsed();
        if elapsed >= run.duration {
            self.stop(window);
            cx.notify();
            return;
        }
        let t = (elapsed.as_secs_f32() / run.duration.as_secs_f32()).min(1.0);
        let (bounds, radius) = placement(geometry);
        match self.raster.draw(bounds, radius, t, window) {
            Ok(texture) => self.frame = Some((bounds, texture)),
            Err(error) => {
                report_fallback(&error);
                self.stop(window);
                cx.notify();
                return;
            }
        }
        cx.notify();
        self.schedule_sample(window, cx);
    }

    pub(super) fn fallback_layer(&self) -> Option<impl IntoElement + use<>> {
        self.frame.map(|(bounds, texture)| {
            canvas(
                |_, _, _| (),
                move |_, (), window, _| drop(window.paint_dynamic_texture(bounds, texture)),
            )
            .absolute()
            .inset_0()
        })
    }
}

fn placement(geometry: CommandBarGeometry) -> (Bounds<Pixels>, Pixels) {
    let radius = px(geometry.corner_radius_dip);
    (
        geometry.local_card_bounds(),
        (radius - OVERLAY.border_width).max(px(0.0)),
    )
}

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| log::warn!("command bar: edge shimmer backend unavailable: {error}"));
}

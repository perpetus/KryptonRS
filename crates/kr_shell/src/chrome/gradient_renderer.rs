//! Off-thread dithered workspace gradient rasterizer
//! (ported from `theme_gradient_renderer.cpp:30-157, 359-431, 579-634`).
//!
//! Rasterizes multi-layer linear/radial workspace gradients in shared
//! window-client physical pixels with interleaved gradient noise (`ditherAmplitude = 1`)
//! on `cx.background_executor()`, returning a cached GPUI `RenderImage`.
//! Includes overscan (`16` physical px) and horizontal drag lookahead (`128` DIPs)
//! so resizing the sidebar reuses one frame without re-rasterizing per move.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, Context, ImageFrame, RenderImage, Task};
use kr_core::{
    core::{
        color::Color,
        geometry::{Point, Rect},
    },
    presentation::theme_gradient::{GradientKind, ThemeGradient, gradient_circle, gradient_line},
};

use super::gradient_transition::{BlendBatch, GradientTransition};

/// `workspaceGradient.ditherAmplitude` from `design/tokens.json:881`.
const DITHER_AMPLITUDE: f32 = 1.0 / 255.0;
/// Maximum physical texture dimension (`theme_gradient_renderer.cpp:138`).
const MAX_DIMENSION: f32 = 16_384.0;
/// Overscan margin in physical pixels (`theme_gradient_renderer.cpp:144`).
const OVERSCAN_PX: i32 = 16;
/// Horizontal drag lookahead in DIPs (`theme_gradient_renderer.cpp:614`).
const DRAG_LOOKAHEAD_DIP: f32 = 128.0;

/// Physical pixel rectangle covered by a rasterized gradient bitmap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GradientCoverage {
    pub(crate) gradient: ThemeGradient,
    pub(crate) client: Rect,
    pub(crate) scale: f32,
    pub(crate) origin: Point,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl GradientCoverage {
    #[expect(
        clippy::float_cmp,
        reason = "Exact scale/client/gradient cache-key match mirrors theme_gradient_renderer.cpp:121-131"
    )]
    fn contains(&self, request: &GradientRequest) -> bool {
        let req_w = (request.region.width * request.scale).ceil();
        let req_h = (request.region.height * request.scale).ceil();
        request.scale == self.scale
            && request.client == self.client
            && request.gradient == self.gradient
            && request.pixel_origin.x >= self.origin.x
            && request.pixel_origin.y >= self.origin.y
            && request.pixel_origin.x + req_w <= self.origin.x + self.width as f32
            && request.pixel_origin.y + req_h <= self.origin.y + self.height as f32
    }
}

/// Parameters for one background gradient rasterization request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GradientRequest {
    pub(crate) gradient: ThemeGradient,
    pub(crate) client: Rect,
    pub(crate) region: Rect,
    pub(crate) pixel_origin: Point,
    pub(crate) scale: f32,
}

/// A completed dithered gradient bitmap ready for `window.paint_image`.
#[derive(Clone)]
pub(crate) struct RenderedGradient {
    pub(crate) coverage: GradientCoverage,
    pub(crate) image: Arc<RenderImage>,
}

/// Entity owning the asynchronous dithered gradient bitmap for one surface.
pub(crate) struct GradientSurface {
    shown: Option<RenderedGradient>,
    requested: Option<GradientCoverage>,
    pending: Option<GradientRequest>,
    revision: u64,
    in_flight: Option<Task<()>>,
    transition: Option<GradientTransition>,
    /// Finishes a raster whose theme already changed. A surface too large to
    /// rasterize within a frame would otherwise stand still while a colour is
    /// dragged.
    follows: bool,
}

impl GradientSurface {
    pub(crate) const fn new() -> Self {
        Self::with_policy(false)
    }

    /// A surface that keeps up with a theme changing every frame, one raster
    /// behind it.
    pub(crate) const fn following() -> Self {
        Self::with_policy(true)
    }

    const fn with_policy(follows: bool) -> Self {
        Self {
            shown: None,
            requested: None,
            pending: None,
            revision: 0,
            in_flight: None,
            transition: None,
            follows,
        }
    }

    /// Clears any cached bitmap and cancels in-flight work.
    pub(crate) fn clear(&mut self, cx: &mut App) {
        self.cancel_blend(cx);
        if self.shown.is_some()
            || self.requested.is_some()
            || self.pending.is_some()
            || self.in_flight.is_some()
        {
            self.revision = self.revision.wrapping_add(1);
            self.shown = None;
            self.requested = None;
            self.pending = None;
            self.in_flight = None;
        }
    }

    /// Retains the cached bitmap while a compact reveal surface is hidden or
    /// retracting, clearing it only if the gradient or display scale changed.
    #[expect(
        clippy::float_cmp,
        reason = "Exact scale/gradient equality matches GradientCoverage::contains"
    )]
    pub(crate) fn retain_for_theme(&mut self, gradient: ThemeGradient, scale: f32, cx: &mut App) {
        self.cancel_blend(cx);
        let stale = self.shown.as_ref().is_some_and(|frame| {
            frame.coverage.gradient != gradient || frame.coverage.scale != scale
        }) || self
            .requested
            .is_some_and(|cov| cov.gradient != gradient || cov.scale != scale);
        if stale {
            self.clear(cx);
        } else {
            self.pending = None;
        }
    }

    /// Returns the most recently completed bitmap, if any.
    pub(crate) fn shown(&self) -> Option<&RenderedGradient> {
        self.shown.as_ref()
    }

    #[expect(
        clippy::float_cmp,
        reason = "Blend sources must share exact raster geometry"
    )]
    pub(crate) fn can_blend(&self, gradient: ThemeGradient, client: Rect, scale: f32) -> bool {
        self.shown.as_ref().is_some_and(|frame| {
            let coverage = frame.coverage;
            coverage.gradient != gradient && coverage.client == client && coverage.scale == scale
        })
    }

    /// Starts the workspace blend toward `target`. `seed` carries a swipe
    /// preview's current opacity and its already rasterized target frame, so
    /// the blend continues from what the swipe showed.
    pub(crate) fn begin_blend(
        &mut self,
        batch: BlendBatch,
        target: ThemeGradient,
        seed: Option<(f32, RenderedGradient)>,
        cx: &mut App,
    ) {
        let reversal = self
            .transition
            .as_ref()
            .filter(|old| old.previous.coverage.gradient == target)
            .map(|old| {
                let progress = old.batch.sample(Instant::now()).0;
                let opacity = old.from + (1.0 - old.from) * progress;
                (old.previous.clone(), 1.0 - opacity)
            });
        let seed = seed.filter(|(fraction, frame)| {
            frame.coverage.gradient == target && fraction.is_finite() && *fraction > 0.0
        });
        self.cancel_blend(cx);
        let previous = self.shown.clone();
        let from = if let Some((reused, opacity)) = reversal {
            self.shown = Some(reused);
            opacity
        } else if let Some((fraction, frame)) = seed {
            self.shown = Some(frame);
            fraction.min(1.0)
        } else {
            0.0
        };
        if let Some(previous) = previous {
            self.transition = Some(GradientTransition {
                previous,
                batch,
                waiting: true,
                from,
            });
        } else {
            batch.ready(cx);
        }
    }

    pub(crate) fn cancel_blend(&mut self, cx: &mut App) {
        if let Some(mut transition) = self.transition.take() {
            transition.release(cx);
        }
    }

    pub(super) fn blend(&self, now: Instant) -> Option<(&RenderedGradient, f32, bool)> {
        let state = self.transition.as_ref()?;
        let (progress, running) = state.batch.sample(now);
        let fraction = state.from + (1.0 - state.from) * progress;
        (fraction < 1.0).then_some((&state.previous, fraction, running))
    }

    pub(super) fn backdrop_clock(&self) -> Option<(Instant, Duration, f32)> {
        let transition = self.transition.as_ref()?;
        let (started, duration) = transition.batch.timing()?;
        Some((started, duration, transition.from))
    }

    pub(super) fn discard_completed_blend(&mut self, now: Instant) {
        if self
            .transition
            .as_ref()
            .is_some_and(|blend| blend.batch.sample(now).0 >= 1.0)
        {
            self.transition = None;
        }
    }

    /// Ensures the surface covers `request`, spawning an off-thread raster
    /// only when neither the shown nor in-flight coverage already contains it.
    #[expect(
        clippy::float_cmp,
        reason = "Drag lookahead checks exact scale/client/gradient equality matching theme_gradient_renderer.cpp:611-613"
    )]
    pub(crate) fn ensure(&mut self, mut request: GradientRequest, cx: &mut Context<Self>) {
        if request.gradient.layers().is_empty()
            || request.region.is_empty()
            || request.client.is_empty()
            || request.scale <= 0.0
        {
            self.clear(cx);
            return;
        }

        if self
            .shown
            .as_ref()
            .is_some_and(|frame| frame.coverage.contains(&request))
        {
            if self.requested.is_some() || self.pending.is_some() || self.in_flight.is_some() {
                self.revision = self.revision.wrapping_add(1);
                self.requested = None;
                self.pending = None;
                self.in_flight = None;
            }
            if let Some(transition) = self.transition.as_mut() {
                transition.release(cx);
            }
            return;
        }

        if self
            .requested
            .as_ref()
            .is_some_and(|cov| cov.contains(&request))
        {
            self.pending = None;
            return;
        }

        // During live window or sidebar resizes, let the active same-theme
        // raster finish and coalesce intermediate pixels into one follow-up
        // request instead of cancelling every tick and starving completion.
        if self.in_flight.is_some()
            && self.requested.is_some_and(|cov| {
                (self.follows || cov.gradient == request.gradient) && cov.scale == request.scale
            })
        {
            self.pending = Some(request);
            return;
        }

        // Drag lookahead (`theme_gradient_renderer.cpp:611-624`): if only the
        // region moved/resized inside an unchanged client, rasterize ahead
        // horizontally by 128 DIPs so splitter drags reuse one bitmap.
        let last_cov = self
            .requested
            .or_else(|| self.shown.as_ref().map(|frame| frame.coverage));
        if let Some(last) = last_cov
            && last.scale == request.scale
            && last.client == request.client
            && last.gradient == request.gradient
        {
            let reach = (DRAG_LOOKAHEAD_DIP * request.scale).round();
            let right_edge = request.pixel_origin.x + (request.region.width * request.scale).ceil();
            let left = request.pixel_origin.x.clamp(0.0, reach);
            let right =
                ((request.client.width * request.scale).round() - right_edge).clamp(0.0, reach);
            request.pixel_origin.x -= left;
            request.region.x -= left / request.scale;
            request.region.width += (left + right) / request.scale;
        }

        let Some(coverage) = frame_coverage(&request) else {
            self.clear(cx);
            return;
        };

        self.revision = self.revision.wrapping_add(1);
        let revision = self.revision;
        self.requested = Some(coverage);
        self.pending = None;

        let bg = cx.background_executor().clone();
        let weak = cx.entity().downgrade();
        self.in_flight = Some(cx.spawn(async move |_, cx| {
            let rendered = bg.spawn(async move { rasterize_gradient(coverage) }).await;
            drop(weak.update(cx, |this, cx| {
                if this.revision != revision {
                    return;
                }
                this.requested = None;
                this.in_flight = None;
                if let Some(image) = rendered {
                    this.shown = Some(RenderedGradient { coverage, image });
                    cx.notify();
                }
                if let Some(transition) = this.transition.as_mut() {
                    transition.release(cx);
                }
                if let Some(next) = this.pending.take() {
                    this.ensure(next, cx);
                }
            }));
        }));
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Physical dimensions are validated positive and capped at MAX_DIMENSION (16384)"
)]
fn frame_coverage(request: &GradientRequest) -> Option<GradientCoverage> {
    let vis_w = (request.region.width * request.scale).ceil();
    let vis_h = (request.region.height * request.scale).ceil();
    if !(vis_w > 0.0 && vis_h > 0.0 && vis_w <= MAX_DIMENSION && vis_h <= MAX_DIMENSION) {
        return None;
    }
    let vis_w_i = vis_w as i32;
    let vis_h_i = vis_h as i32;
    let max_i = MAX_DIMENSION as i32;
    let margin = |extent: i32| {
        OVERSCAN_PX
            .min(extent / 16)
            .min((max_i - extent) / 2)
            .max(0)
    };
    let pad_x = margin(vis_w_i);
    let pad_y = margin(vis_h_i);
    let width = (vis_w_i + 2 * pad_x).max(1) as u32;
    let height = (vis_h_i + 2 * pad_y).max(1) as u32;
    Some(GradientCoverage {
        gradient: request.gradient,
        client: request.client,
        scale: request.scale,
        origin: Point {
            x: request.pixel_origin.x - pad_x as f32,
            y: request.pixel_origin.y - pad_y as f32,
        },
        width,
        height,
    })
}

#[derive(Clone, Copy)]
struct PreparedLayer {
    color: [f32; 3],
    origin: Point,
    axis: Point,
    start: f32,
    inv_fade: f32,
    radial: bool,
}

#[inline]
fn channels(color: Color) -> [f32; 3] {
    [
        f32::from(color.r()) / 255.0,
        f32::from(color.g()) / 255.0,
        f32::from(color.b()) / 255.0,
    ]
}

#[inline]
fn fract(value: f32) -> f32 {
    value - value.floor()
}

#[inline]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Quantized channel is clamped to [0, 1] before scaling to [0, 255]"
)]
fn quantize(value: f32, noise: f32) -> u8 {
    ((value + noise).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Rasterizes `coverage` into an opaque BGRA [`RenderImage`] using KryptonUI's
/// exact interleaved gradient noise formula (`theme_gradient_renderer.cpp:65-103`).
fn rasterize_gradient(coverage: GradientCoverage) -> Option<Arc<RenderImage>> {
    let raw_layers = coverage.gradient.layers();
    if raw_layers.is_empty() || coverage.width == 0 || coverage.height == 0 {
        return None;
    }

    let mut layers = [PreparedLayer {
        color: [0.0; 3],
        origin: Point::default(),
        axis: Point::default(),
        start: 0.0,
        inv_fade: 1.0,
        radial: false,
    }; 3];
    let layer_count = raw_layers.len().min(3);

    for (raw, out) in raw_layers.iter().zip(layers.iter_mut()) {
        let fade = raw.end - raw.start;
        out.color = channels(raw.color);
        out.start = raw.start;
        out.inv_fade = if fade.abs() > f32::EPSILON {
            1.0 / fade
        } else {
            0.0
        };
        match raw.kind {
            GradientKind::Radial { center_x } => {
                let (center, radius) = gradient_circle(center_x, coverage.client);
                out.radial = true;
                out.origin = center;
                out.axis = Point {
                    x: if radius > 0.0 { 1.0 / radius } else { 0.0 },
                    y: 0.0,
                };
            }
            GradientKind::Linear { angle } => {
                let [start, end] = gradient_line(angle, coverage.client);
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let len_sq = dx * dx + dy * dy;
                out.radial = false;
                out.origin = start;
                out.axis = if len_sq > 0.0 {
                    Point {
                        x: dx / len_sq,
                        y: dy / len_sq,
                    }
                } else {
                    Point::default()
                };
            }
        }
    }

    let width = coverage.width as usize;
    let height = coverage.height as usize;
    let total_bytes = width.checked_mul(height)?.checked_mul(4)?;
    let mut bytes = vec![0_u8; total_bytes];

    let base = channels(coverage.gradient.base);
    let active_layers = layers.get(..layer_count)?;
    let inv_scale = 1.0 / coverage.scale;

    for (y, row) in bytes.chunks_exact_mut(width * 4).enumerate() {
        let pixel_y = y as f32 + coverage.origin.y;
        let dip_y = coverage.client.y + (pixel_y + 0.5) * inv_scale;
        let noise_y = pixel_y * 0.005_837_15;

        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let pixel_x = x as f32 + coverage.origin.x;
            let dip_x = coverage.client.x + (pixel_x + 0.5) * inv_scale;
            let mut color = base;

            for layer in active_layers {
                let dx = dip_x - layer.origin.x;
                let dy = dip_y - layer.origin.y;
                let at = if layer.radial {
                    dx.hypot(dy) * layer.axis.x
                } else {
                    dx * layer.axis.x + dy * layer.axis.y
                };
                let opacity = 1.0 - ((at - layer.start) * layer.inv_fade).clamp(0.0, 1.0);
                color[0] += (layer.color[0] - color[0]) * opacity;
                color[1] += (layer.color[1] - color[1]) * opacity;
                color[2] += (layer.color[2] - color[2]) * opacity;
            }

            let dot = pixel_x * 0.067_110_56 + noise_y;
            let dither = (fract(52.982_918 * fract(dot)) - 0.5) * DITHER_AMPLITUDE;
            pixel[0] = quantize(color[2], dither);
            pixel[1] = quantize(color[1], dither);
            pixel[2] = quantize(color[0], dither);
            pixel[3] = 0xFF;
        }
    }

    let frame =
        ImageFrame::from_bgra(coverage.width, coverage.height, bytes, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames(vec![frame])))
}

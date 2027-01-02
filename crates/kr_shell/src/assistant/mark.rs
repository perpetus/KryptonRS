//! The product mark that draws itself, and carries light while the assistant
//! works. It redraws only while it moves.

use std::{sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    Context, DevicePixels, DynamicTexture, Pixels, Render, RenderImage, Role, Window, canvas, div,
    img, size,
};
use kr_ui::{
    ActiveTheme as _,
    spring::Clock,
    tokens::{
        motion::{CubicBezier, curves},
        start_page::MARK_MOTION,
    },
};

use crate::chrome::{
    krypton_mark::{MarkFrame, MarkLight, STROKES, draw_mark, rasterize_mark},
    raster_texture::RasterTexture,
    tween::Tween,
};

const LINEAR: CubicBezier = CubicBezier::new(0.0, 0.0, 1.0, 1.0);

/// What the view shows until its next frame.
enum Shown {
    /// The finished mark, kept in the atlas.
    Still(u32, Arc<RenderImage>),
    Moving(u32, MarkFrame, DynamicTexture),
}

pub(crate) struct AnimatedMark {
    side: Pixels,
    strokes: [Tween; STROKES],
    sweep: Option<Tween>,
    /// When the light began to run.
    working: Option<Instant>,
    /// An entrance or a sweep that starts with the next frame.
    enters: bool,
    sweeps: bool,
    shown: Option<Shown>,
    texture: RasterTexture,
    pixels: Vec<u8>,
}

impl AnimatedMark {
    pub(crate) fn new(side: Pixels) -> Self {
        Self {
            side,
            strokes: [Tween::rest(1.0, Instant::now()); STROKES],
            sweep: None,
            working: None,
            enters: false,
            sweeps: false,
            shown: None,
            texture: RasterTexture::default(),
            pixels: Vec::new(),
        }
    }

    /// Draws the mark stroke by stroke, and passes a light over it.
    pub(crate) fn enter(&mut self, cx: &mut Context<Self>) {
        self.enters = true;
        cx.notify();
    }

    /// Passes a light over the mark, unless one is on its way.
    pub(crate) fn sweep(&mut self, cx: &mut Context<Self>) {
        if self.sweep.is_none() && self.working.is_none() {
            self.sweeps = true;
            cx.notify();
        }
    }

    /// Runs light through the strokes for as long as an answer is on its way.
    pub(crate) fn set_working(&mut self, working: bool, cx: &mut Context<Self>) {
        if self.working.is_some() != working {
            self.working = working.then(Instant::now);
            cx.notify();
        }
    }

    fn start(&mut self, clock: Clock) {
        let sweep = |delay: f32| Tween::run(0.0, 1.0, MARK_MOTION.sweep_ms, delay, LINEAR, clock);
        if std::mem::take(&mut self.enters) {
            for (index, stroke) in self.strokes.iter_mut().enumerate() {
                *stroke = Tween::run(
                    0.0,
                    1.0,
                    MARK_MOTION.draw_ms,
                    MARK_MOTION.draw_stagger_ms * index as f32,
                    curves::ONBOARDING_EASE_OUT,
                    clock,
                );
            }
            self.sweeps = false;
            self.sweep = Some(sweep(MARK_MOTION.sweep_delay_ms));
        }
        if std::mem::take(&mut self.sweeps) {
            self.sweep = Some(sweep(0.0));
        }
        if self.sweep.is_some_and(|sweep| !sweep.moving(clock.now)) {
            self.sweep = None;
        }
    }

    fn frame(&self, clock: Clock) -> MarkFrame {
        let light = match (self.working.filter(|_| clock.animate), self.sweep) {
            (Some(began), _) => {
                let elapsed = clock.now.saturating_duration_since(began).as_secs_f32();
                let round = clock.span(MARK_MOTION.run_ms).as_secs_f32().max(0.1);
                // Steps, so that a fast display doesn't draw the same light twice.
                let step = 1.0 / (MARK_MOTION.run_rate * round);
                MarkLight::Run(((elapsed / round).fract() / step).floor() * step)
            }
            (None, Some(sweep)) => MarkLight::Sweep(sweep.value(clock.now)),
            (None, None) => MarkLight::None,
        };
        MarkFrame {
            drawn: self.strokes.map(|stroke| stroke.value(clock.now)),
            light,
            glossy: true,
        }
    }

    /// Keeps a still mark as an image and a moving one in one texture.
    fn show(&mut self, side: u32, frame: MarkFrame, still: bool, window: &mut Window) {
        let fresh = match &self.shown {
            Some(Shown::Still(shown, _)) => still && *shown == side,
            Some(Shown::Moving(shown, last, _)) => !still && *shown == side && *last == frame,
            None => false,
        };
        if fresh {
            return;
        }
        if let Some(Shown::Still(_, image)) = self.shown.take() {
            window.on_next_frame(move |window, _| {
                if let Err(error) = window.drop_image(image) {
                    log::warn!("assistant: a mark could not be freed: {error}");
                }
            });
        }
        self.shown = if still {
            self.texture = RasterTexture::default();
            self.pixels = Vec::new();
            rasterize_mark(side, frame).map(|image| Shown::Still(side, image))
        } else {
            draw_mark(&mut self.pixels, side, frame);
            let extent = DevicePixels(side.cast_signed());
            self.texture
                .upload(size(extent, extent), &self.pixels, side * 4, window)
                .map(|texture| Shown::Moving(side, frame, texture))
                .inspect_err(|error| log::warn!("assistant: the mark cannot move: {error}"))
                .ok()
        };
    }
}

impl Render for AnimatedMark {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let clock = Clock {
            now: Instant::now(),
            speed: theme.customization.motion_speed.scale(),
            animate: theme.animations_enabled(cx),
        };
        self.start(clock);
        let moving = clock.animate
            && (self.working.is_some()
                || self.sweep.is_some()
                || self.strokes.iter().any(|stroke| stroke.moving(clock.now)));
        let frame = self.frame(clock);
        self.show(pixels_of(self.side, window), frame, !moving, window);
        if moving {
            window.request_animation_frame();
        }
        div()
            .id("krypton-mark")
            .role(Role::Image)
            .aria_label("Krypton")
            .flex_none()
            .size(self.side)
            .on_hover(cx.listener(|mark, hovered: &bool, _, cx| {
                if *hovered {
                    mark.sweep(cx);
                }
            }))
            .map(|mark| match &self.shown {
                Some(Shown::Still(_, image)) => mark.child(img(Arc::clone(image)).size_full()),
                Some(Shown::Moving(_, _, texture)) => {
                    let texture = *texture;
                    mark.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                drop(window.paint_dynamic_texture(bounds, texture));
                            },
                        )
                        .size_full(),
                    )
                }
                None => mark,
            })
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The mark is at most a few hundred pixels wide"
)]
fn pixels_of(side: Pixels, window: &Window) -> u32 {
    (f32::from(side) * window.scale_factor().clamp(0.5, 8.0)).ceil() as u32
}

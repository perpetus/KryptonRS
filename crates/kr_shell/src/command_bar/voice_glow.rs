//! The light on the bar's bottom edge while the browser listens
//! (`voice_glow.cpp:639-786`). The compositor runs it when available. The
//! fallback draws frames off the UI thread for as long as the light shows.

use std::{
    sync::Once,
    time::{Duration, Instant},
};

use gpui::{
    Bounds, Context, DynamicTexture, IntoElement, Pixels, Task, Window, canvas, prelude::*,
};
use kr_ui::{
    tokens::{search::VoiceGlowThemePalette, voice_glow::FADE_OUT_MS},
    voice_glow::{VoiceGlowPlacement, VoiceGlowVisual, voice_glow_compositor},
};

use super::{
    raster_texture::RasterTexture,
    view::CommandBarView,
    voice_glow_raster::{VoiceFrame, VoicePixels},
    voice_glow_timeline::VoiceTimeline,
};

const FALLBACK_INTERVAL: Duration = Duration::from_millis(33);

/// What the command bar wants from the light.
#[derive(Clone, Copy)]
pub(super) struct VoiceGlowRequest {
    /// The browser listens and motion is allowed.
    pub(super) listening: bool,
    pub(super) animated: bool,
    pub(super) serial: u32,
    pub(super) level: f32,
    /// The bar's content has its own layer above the light.
    pub(super) layered: bool,
    pub(super) placement: VoiceGlowPlacement,
    pub(super) theme: VoiceGlowThemePalette,
}

#[derive(Default)]
pub(super) struct VoiceGlow {
    shown: bool,
    serial: u32,
    /// Drops results that belong to an earlier light.
    generation: u64,
    run: Run,
    visual: Option<Box<dyn VoiceGlowVisual>>,
    /// Set once the compositor refused, so later lights go straight to frames.
    visual_failed: bool,
    texture: RasterTexture,
    frame: Option<(Bounds<Pixels>, DynamicTexture)>,
    task: Option<Task<()>>,
}

#[derive(Default)]
enum Run {
    #[default]
    Rest,
    Compositor,
    Frames(Box<Frames>),
}

/// A light drawn here.
struct Frames {
    timeline: VoiceTimeline,
    placement: VoiceGlowPlacement,
    theme: VoiceGlowThemePalette,
}

impl VoiceGlow {
    pub(super) fn sync(
        &mut self,
        request: &VoiceGlowRequest,
        window: &Window,
        cx: &Context<CommandBarView>,
    ) {
        if !request.listening || !request.animated {
            self.serial = request.serial;
            if self.shown && request.animated {
                self.fade_out(cx);
            } else if !request.animated {
                self.stop();
            }
            return;
        }
        if self.shown {
            self.follow(request);
        } else {
            self.serial = request.serial;
            self.show(request, window, cx);
        }
        if self.serial != request.serial {
            self.serial = request.serial;
            self.pulse(request.level);
        }
    }

    /// Keeps a visible light on the bar while its height moves.
    pub(super) fn place(&mut self, placement: VoiceGlowPlacement) {
        match &mut self.run {
            Run::Rest => {}
            Run::Compositor => {
                let result = self
                    .visual
                    .as_mut()
                    .map_or(Ok(()), |visual| visual.place(placement));
                self.check(result);
            }
            Run::Frames(frames) => frames.placement = placement,
        }
    }

    pub(super) fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.shown = false;
        self.task = None;
        self.frame = None;
        if matches!(std::mem::take(&mut self.run), Run::Compositor)
            && let Some(visual) = self.visual.as_mut()
        {
            visual.stop();
        }
    }

    fn show(&mut self, request: &VoiceGlowRequest, window: &Window, cx: &Context<CommandBarView>) {
        self.generation = self.generation.wrapping_add(1);
        self.shown = true;
        if let Run::Frames(frames) = &mut self.run {
            frames.timeline.fade(true, Instant::now());
            self.follow(request);
            return;
        }
        // Ends the rest that a fade-out had scheduled.
        self.task = None;
        if self.show_on_compositor(request, window, cx) {
            self.run = Run::Compositor;
            return;
        }
        self.run = Run::Frames(Box::new(Frames {
            timeline: VoiceTimeline::new(Instant::now()),
            placement: request.placement,
            theme: request.theme,
        }));
        self.draw_frames(window, cx);
    }

    fn show_on_compositor(
        &mut self,
        request: &VoiceGlowRequest,
        window: &Window,
        cx: &Context<CommandBarView>,
    ) -> bool {
        // Without its own layer the bar's text would sit below the light.
        if self.visual_failed || !request.layered {
            return false;
        }
        let Some(factory) = voice_glow_compositor(cx) else {
            return false;
        };
        let visual = self.visual.get_or_insert_with(factory);
        match visual.show(window, request.placement, &request.theme) {
            Ok(()) => true,
            Err(error) => {
                self.visual = None;
                self.visual_failed = true;
                report_fallback(&error);
                false
            }
        }
    }

    fn follow(&mut self, request: &VoiceGlowRequest) {
        match &mut self.run {
            Run::Rest => {}
            Run::Compositor => {
                let result = self.visual.as_mut().map_or(Ok(()), |visual| {
                    visual.place(request.placement)?;
                    visual.recolor(&request.theme)
                });
                self.check(result);
            }
            Run::Frames(frames) => {
                frames.placement = request.placement;
                frames.theme = request.theme;
            }
        }
    }

    fn pulse(&mut self, level: f32) {
        match &mut self.run {
            Run::Rest => {}
            Run::Compositor => {
                let result = self
                    .visual
                    .as_mut()
                    .map_or(Ok(()), |visual| visual.pulse(level));
                self.check(result);
            }
            Run::Frames(frames) => frames.timeline.pulse(level, Instant::now()),
        }
    }

    fn fade_out(&mut self, cx: &Context<CommandBarView>) {
        self.shown = false;
        match &mut self.run {
            Run::Rest => {}
            Run::Compositor => {
                let result = self
                    .visual
                    .as_mut()
                    .map_or(Ok(()), |visual| visual.fade_out());
                if result.is_err() {
                    self.check(result);
                    return;
                }
                // The loops cost composition time until they stop.
                self.generation = self.generation.wrapping_add(1);
                let generation = self.generation;
                self.task = Some(cx.spawn(async move |weak, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(FADE_OUT_MS / 1000.0))
                        .await;
                    drop(weak.update(cx, |view, _| {
                        let glow = view.voice_glow_mut();
                        if glow.generation == generation {
                            glow.stop();
                        }
                    }));
                }));
            }
            // The frame loop ends itself once the light is dark.
            Run::Frames(frames) => frames.timeline.fade(false, Instant::now()),
        }
    }

    /// Ends this light when the compositor lost it. The next one draws frames.
    fn check(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            report_fallback(&error);
            self.stop();
            self.visual = None;
            self.visual_failed = true;
        }
    }

    /// Draws one frame at a time until the light has faded out.
    fn draw_frames(&mut self, window: &Window, cx: &Context<CommandBarView>) {
        let handle = window.window_handle();
        self.task = Some(cx.spawn(async move |weak, cx| {
            let mut bytes = Vec::new();
            loop {
                let started = Instant::now();
                let Ok(Some(frame)) = weak.update(cx, |view, cx| {
                    let frame = view.voice_glow_mut().next_frame(started);
                    if frame.is_none() {
                        cx.notify();
                    }
                    frame
                }) else {
                    return;
                };
                let reused = std::mem::take(&mut bytes);
                let drawn = cx
                    .background_executor()
                    .spawn(async move { frame.draw(reused) })
                    .await;
                if let Some(pixels) = drawn {
                    let shown = handle.update(cx, |_, window, cx| {
                        weak.update(cx, |view, cx| {
                            let shown = view.voice_glow_mut().present(&pixels, window);
                            cx.notify();
                            shown
                        })
                    });
                    if !matches!(shown, Ok(Ok(true))) {
                        return;
                    }
                    bytes = pixels.bytes;
                }
                cx.background_executor()
                    .timer(FALLBACK_INTERVAL.saturating_sub(started.elapsed()))
                    .await;
            }
        }));
    }

    /// The frame to draw now, or `None` once the light is dark.
    fn next_frame(&mut self, now: Instant) -> Option<VoiceFrame> {
        let Run::Frames(frames) = &self.run else {
            return None;
        };
        let sample = frames.timeline.sample(now);
        if !self.shown && sample.opacity <= 0.0 {
            self.run = Run::Rest;
            self.frame = None;
            return None;
        }
        Some(VoiceFrame {
            placement: frames.placement,
            theme: frames.theme,
            sample,
        })
    }

    fn present(&mut self, pixels: &VoicePixels, window: &mut Window) -> bool {
        match self
            .texture
            .upload(pixels.size, &pixels.bytes, pixels.stride, window)
        {
            Ok(texture) => {
                self.frame = Some((pixels.bounds, texture));
                true
            }
            Err(error) => {
                report_fallback(&error);
                self.run = Run::Rest;
                self.frame = None;
                false
            }
        }
    }

    /// The drawn light, for the bottom of the bar's content.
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

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED
        .call_once(|| log::warn!("command bar: the dictation light left the compositor: {error}"));
}

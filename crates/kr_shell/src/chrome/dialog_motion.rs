//! The ContentDialog smoke fade and independently scaled center card.

use std::{
    sync::Once,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, CompositionSurfaceId, CompositorMotion, CompositorMotionKey, IntoElement,
    SubtreeTransform, Window, point, px, transformed,
};
use kr_ui::{Theme, composition_layer::CompositionLayer, last_frame, tokens::multi_page::dialog};

#[derive(Clone, Copy)]
enum Direction {
    Show,
    Hide,
}

impl Direction {
    fn sample(self, elapsed: Duration, timings: Timings) -> (f32, f32) {
        let fade = fraction(elapsed, timings.fade);
        let scale = dialog::SCALE_CURVE.evaluate(fraction(elapsed, timings.scale));
        let (opacity, growth) = match self {
            Self::Show => (fade, 1.0 - scale),
            Self::Hide => (1.0 - fade, scale),
        };
        (opacity, 1.0 + (dialog::REST_SCALE - 1.0) * growth)
    }
}

#[derive(Clone, Copy)]
struct Timings {
    fade: Duration,
    scale: Duration,
}

impl Timings {
    fn new(direction: Direction, theme: &Theme) -> Self {
        Self {
            fade: theme.duration(dialog::FADE_MS),
            scale: theme.duration(match direction {
                Direction::Show => dialog::SCALE_IN_MS,
                Direction::Hide => dialog::SCALE_OUT_MS,
            }),
        }
    }
}

struct Clock {
    direction: Direction,
    timings: Timings,
    started: Instant,
    /// A last frame is certain.
    ends: bool,
}

/// Retained smoke and card layers. Entry uses the scene transform because it
/// also transforms interactive hitboxes. After hand-back the exit is visual-only.
pub(crate) struct DialogMotion {
    card: Option<CompositionSurfaceId>,
    clock: Option<Clock>,
    retiring: bool,
    grouped: bool,
}

impl DialogMotion {
    pub(crate) fn new(window: &Window) -> Self {
        let card = window
            .enable_system_composition()
            .and_then(|composition| composition.create_gpui_surface(None))
            .inspect_err(|error| report_fallback(error))
            .ok()
            .map(|surface| surface.id());
        Self {
            card,
            clock: None,
            retiring: false,
            grouped: false,
        }
    }

    pub(crate) fn start(&mut self, window: &Window, theme: &Theme, cx: &App) {
        self.reset(window);
        if theme.animations_enabled(cx) {
            let timings = Timings::new(Direction::Show, theme);
            self.grouped = !timings.fade.is_zero()
                && window.window_composition().is_some_and(|composition| {
                    composition
                        .fade_window_group(0.0, 1.0, timings.fade)
                        .inspect_err(|error| report_fallback(error))
                        .is_ok()
                });
            self.begin(Direction::Show, timings);
        }
    }

    fn begin(&mut self, direction: Direction, timings: Timings) {
        self.clock = Some(Clock {
            direction,
            timings,
            started: Instant::now(),
            ends: false,
        });
    }

    pub(crate) fn reset(&mut self, window: &Window) {
        if let Some(composition) = window.window_composition() {
            if self.retiring
                && let Some(card) = self.card
            {
                drop(composition.stop_compositor_motion(card));
            }
            if self.grouped {
                drop(composition.reset_window_group_fade());
            }
        }
        self.grouped = false;
        self.clock = None;
        self.retiring = false;
    }

    pub(crate) fn retire(&mut self, window: &Window, theme: &Theme, cx: &App) -> Option<Duration> {
        let timings = Timings::new(Direction::Hide, theme);
        if !theme.animations_enabled(cx)
            || timings.fade.is_zero()
            || !window.retire_anchored_popup_input()
        {
            return None;
        }
        self.retiring = true;
        self.clock = None;
        let shown = if self.grouped {
            window
                .window_composition()
                .is_some_and(|composition| composition.reset_window_group_fade().is_ok())
        } else {
            true
        };
        self.grouped = shown && self.play_exit(window, timings);
        if !self.grouped {
            self.begin(Direction::Hide, timings);
        }
        Some(timings.scale.max(timings.fade))
    }

    fn play_exit(&self, window: &Window, timings: Timings) -> bool {
        let Some((composition, card)) = window.window_composition().zip(self.card) else {
            return false;
        };
        let center = window.viewport_size();
        let center = point(center.width / 2.0, center.height / 2.0);
        const INTERVALS: u16 = 32;
        let mut index = 0_u16;
        let card_keys: [CompositorMotionKey; INTERVALS as usize + 1] = std::array::from_fn(|_| {
            let time = f32::from(index) / f32::from(INTERVALS);
            index += 1;
            let (_, scale) = Direction::Hide.sample(timings.scale.mul_f32(time), timings);
            key(time, 1.0, scale)
        });
        let fade = composition.fade_window_group(1.0, 0.0, timings.fade);
        let card_motion = composition.play_compositor_motion(
            card,
            CompositorMotion {
                keys: &card_keys,
                center,
                duration: timings.scale,
            },
        );
        let success = fade.inspect_err(|error| report_fallback(error)).is_ok()
            && card_motion
                .inspect_err(|error| report_fallback(error))
                .is_ok();
        if !success {
            drop(composition.stop_compositor_motion(card));
            drop(composition.reset_window_group_fade());
        }
        success
    }

    pub(crate) fn render(
        &mut self,
        card: impl IntoElement,
        theme: &Theme,
        window: &Window,
        cx: &App,
    ) -> (f32, AnyElement) {
        let (opacity, scale) = self.sample(theme, window, cx);
        let card = if opacity >= 1.0 && scale <= 1.0 {
            card.into_any_element()
        } else {
            transformed(
                card,
                SubtreeTransform {
                    scale,
                    opacity,
                    ..SubtreeTransform::default()
                },
            )
            .into_any_element()
        };
        let card = if let Some(surface) = self.card {
            CompositionLayer::new(card, surface).into_any_element()
        } else {
            card
        };
        (opacity, card)
    }

    fn sample(&mut self, theme: &Theme, window: &Window, cx: &App) -> (f32, f32) {
        let Some(clock) = &mut self.clock else {
            return (1.0, 1.0);
        };
        let elapsed = clock.started.elapsed();
        if !std::mem::replace(&mut clock.ends, true) {
            let length = clock.timings.scale.max(clock.timings.fade);
            last_frame::ensure(length.saturating_sub(elapsed), window, cx);
        }
        let reset_group = self.grouped
            && matches!(clock.direction, Direction::Show)
            && (elapsed >= clock.timings.fade || !theme.animations_enabled(cx));
        if reset_group {
            if let Some(composition) = window.window_composition() {
                drop(
                    composition
                        .reset_window_group_fade()
                        .inspect_err(|error| report_fallback(error)),
                );
            }
            self.grouped = false;
        }
        if elapsed >= clock.timings.scale || !theme.animations_enabled(cx) {
            let settled = match clock.direction {
                Direction::Show => (1.0, 1.0),
                Direction::Hide => (0.0, dialog::REST_SCALE),
            };
            if matches!(clock.direction, Direction::Show) {
                self.clock = None;
            }
            return settled;
        }
        window.request_animation_frame();
        let (opacity, scale) = clock.direction.sample(elapsed, clock.timings);
        (if self.grouped { 1.0 } else { opacity }, scale)
    }
}

fn fraction(elapsed: Duration, duration: Duration) -> f32 {
    if duration.is_zero() {
        1.0
    } else {
        (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
    }
}

fn key(time: f32, opacity: f32, scale: f32) -> CompositorMotionKey {
    CompositorMotionKey {
        time,
        opacity,
        scale,
        offset: point(px(0.0), px(0.0)),
        rotation_degrees: 0.0,
    }
}

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| log::warn!("dialog: using same-scene motion: {error:#}"));
}

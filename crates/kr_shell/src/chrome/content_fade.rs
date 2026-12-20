//! Keep the command-bar content fade independent of the card and its backdrop.

use std::{sync::Once, time::Duration};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, CompositionSurfaceId, CompositorMotion,
    CompositorMotionKey, IntoElement, Window, point, px,
};
use kr_ui::{
    ActiveTheme as _,
    composition_layer::{CompositionLayer, system_composition_probe_enabled},
};

#[derive(Default)]
pub(crate) struct ContentFade {
    surface: Option<CompositionSurfaceId>,
    running: bool,
    fallback: Option<Duration>,
}

impl ContentFade {
    pub(crate) fn new(window: &Window) -> Self {
        let surface = if system_composition_probe_enabled() {
            window
                .enable_system_composition()
                .and_then(|composition| composition.create_gpui_surface(None))
                .inspect_err(|error| report_fallback(error))
                .ok()
                .map(|surface| surface.id())
        } else {
            None
        };
        Self {
            surface,
            ..Self::default()
        }
    }

    pub(crate) const fn surface(&self) -> Option<CompositionSurfaceId> {
        self.surface
    }

    pub(crate) fn start(&mut self, window: &Window, cx: &App) {
        self.start_for(window, cx.theme().motion.fast_ms, cx);
    }

    pub(crate) fn start_for(&mut self, window: &Window, ms: f32, cx: &App) {
        self.stop(window);
        let Some(duration) = duration(ms, cx) else {
            return;
        };
        self.fallback = Some(duration);
        let Some((composition, surface)) = window.window_composition().zip(self.surface) else {
            return;
        };
        let initial = CompositorMotionKey {
            time: 0.0,
            offset: point(px(0.0), px(0.0)),
            scale: 1.0,
            opacity: 0.0,
            rotation_degrees: 0.0,
        };
        let keys = [
            initial,
            CompositorMotionKey {
                time: 1.0,
                opacity: 1.0,
                ..initial
            },
        ];
        self.running = composition
            .play_compositor_motion(
                surface,
                CompositorMotion {
                    keys: &keys,
                    center: initial.offset,
                    duration,
                },
            )
            .inspect_err(|error| report_fallback(error))
            .is_ok();
        if self.running {
            self.fallback = None;
        }
    }

    pub(crate) fn stop(&mut self, window: &Window) {
        if self.running
            && let Some((composition, surface)) = window.window_composition().zip(self.surface)
        {
            drop(composition.stop_compositor_motion(surface));
        }
        self.running = false;
        self.fallback = None;
    }

    pub(crate) fn settle_if_disabled(&mut self, window: &Window, cx: &App) {
        if !cx.theme().animations_enabled(cx) {
            self.stop(window);
        }
    }

    pub(crate) fn wrap<E>(&self, inner: E, serial: u64) -> AnyElement
    where
        E: IntoElement + gpui::Styled + 'static,
    {
        let child = if let Some(duration) = self.fallback {
            inner
                .with_animation(
                    ("popup-content-fade", serial),
                    Animation::new(duration),
                    gpui::Styled::opacity,
                )
                .into_any_element()
        } else {
            inner.into_any_element()
        };
        if let Some(surface) = self.surface {
            CompositionLayer::new(child, surface).into_any_element()
        } else {
            child
        }
    }
}

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| {
        log::warn!("chrome: using the popup content fade fallback: {error}");
    });
}

fn duration(ms: f32, cx: &App) -> Option<Duration> {
    let theme = cx.theme();
    let duration = theme.duration(ms);
    (theme.animations_enabled(cx) && !duration.is_zero()).then_some(duration)
}

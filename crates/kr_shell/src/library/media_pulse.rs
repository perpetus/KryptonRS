//! The placeholders' slow pulse, played by the system compositor.
//!
//! The placeholders are painted once on a surface of their own and only that
//! surface's opacity changes, so the UI thread draws no frames. GPUI's own
//! content sits below every extra surface, which is why the card over the
//! placeholders gets one too. Without a system compositor the placeholders
//! stay still.

use std::{cell::Cell, rc::Rc, sync::Once, time::Duration};

use gpui::prelude::*;
use gpui::{
    AnyElement, CompositionSurfaceId, CompositorMotion, CompositorMotionKey, Context, Div, Task,
    Window, point, px,
};
use kr_ui::{
    ActiveTheme as _,
    composition_layer::{CompositionLayer, system_composition_enabled},
    tokens::{library::LIBRARY, library_panel::PANEL_EASE},
};

use super::media::MediaSection;

/// Pulses in one submitted sequence. The next is queued when it ends, which
/// wakes the UI thread about every two minutes and draws nothing.
const PULSES: u16 = 64;
/// Straight pieces that approximate the easing of each half of a pulse.
const STEPS: u16 = 4;

/// The pair of surfaces, once a window has created them.
pub(crate) type PulseSurfaces = Rc<Cell<Option<Surfaces>>>;

#[derive(Clone, Copy)]
pub(crate) struct Surfaces {
    placeholders: CompositionSurfaceId,
    card: CompositionSurfaceId,
}

pub(super) struct MediaPulse {
    surfaces: PulseSurfaces,
    /// Set once creation was tried, so a failure isn't retried each render.
    tried: bool,
    /// Period of the running pulse.
    period: Option<Duration>,
    next: Option<Task<()>>,
}

/// Opacity keys for a whole sequence, one pulse after another.
fn keys() -> Vec<CompositorMotionKey> {
    let legs = PULSES * 2;
    let total = f32::from(legs * STEPS);
    let depth = 1.0 - LIBRARY.skeleton_pulse_low;
    (0..=legs * STEPS)
        .map(|index| {
            let along = f32::from(index % STEPS) / f32::from(STEPS);
            let eased = PANEL_EASE.evaluate(along);
            // Even legs fade down and odd ones come back up.
            let amount = if (index / STEPS).is_multiple_of(2) {
                eased
            } else {
                1.0 - eased
            };
            CompositorMotionKey {
                time: f32::from(index) / total,
                offset: point(px(0.0), px(0.0)),
                scale: 1.0,
                opacity: 1.0 - depth * amount,
                rotation_degrees: 0.0,
            }
        })
        .collect()
}

fn create_surfaces(window: &Window) -> Option<Surfaces> {
    if !system_composition_enabled() {
        return None;
    }
    let composition = window
        .enable_system_composition()
        .inspect_err(|error| report(error))
        .ok()?;
    let create = || {
        composition
            .create_gpui_surface(None)
            .map(|surface| surface.id())
            .inspect_err(|error| report(error))
            .ok()
    };
    // Later surfaces are above earlier ones.
    let placeholders = create()?;
    let card = create()?;
    Some(Surfaces { placeholders, card })
}

fn report(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| {
        log::warn!("library: the media placeholders stay still: {error}");
    });
}

impl MediaPulse {
    pub(super) const fn new(surfaces: PulseSurfaces) -> Self {
        Self {
            surfaces,
            tried: false,
            period: None,
            next: None,
        }
    }

    /// Starts the pulse, or keeps the running one.
    pub(super) fn start(&mut self, window: &Window, cx: &Context<MediaSection>) {
        let period = cx.theme().duration(LIBRARY.skeleton_pulse_ms);
        if !cx.theme().animations_enabled(cx) || period.is_zero() {
            self.stop(window);
            return;
        }
        if self.period == Some(period) {
            return;
        }
        if !std::mem::replace(&mut self.tried, true) && self.surfaces.get().is_none() {
            self.surfaces.set(create_surfaces(window));
        }
        self.play(period, window, cx);
    }

    fn play(&mut self, period: Duration, window: &Window, cx: &Context<MediaSection>) {
        self.stop(window);
        let Some((composition, surfaces)) = window.window_composition().zip(self.surfaces.get())
        else {
            return;
        };
        let played = composition.play_compositor_motion(
            surfaces.placeholders,
            CompositorMotion {
                keys: &keys(),
                center: point(px(0.0), px(0.0)),
                duration: period * u32::from(PULSES),
            },
        );
        match played {
            Ok(done) => {
                self.period = Some(period);
                self.next = Some(cx.spawn_in(window, async move |media, cx| {
                    done.await;
                    let _closed = media.update_in(cx, |media, window, cx| {
                        media.pulse_mut().play(period, window, cx);
                    });
                }));
            }
            Err(error) => {
                report(&error);
                self.surfaces.set(None);
            }
        }
    }

    /// Stops the pulse and leaves the placeholders fully shown.
    pub(super) fn stop(&mut self, window: &Window) {
        self.next = None;
        if self.period.take().is_some()
            && let Some((composition, surfaces)) =
                window.window_composition().zip(self.surfaces.get())
            && let Err(error) = composition.stop_compositor_motion(surfaces.placeholders)
        {
            report(&error);
        }
    }

    pub(super) fn wrap_placeholders(&self, placeholders: Div) -> AnyElement {
        match self.surfaces.get() {
            Some(surfaces) => {
                CompositionLayer::new(placeholders, surfaces.placeholders).into_any_element()
            }
            None => placeholders.into_any_element(),
        }
    }

    pub(super) fn wrap_card(&self, card: Div) -> AnyElement {
        match self.surfaces.get() {
            Some(surfaces) => CompositionLayer::new(card, surfaces.card).into_any_element(),
            None => card.into_any_element(),
        }
    }
}

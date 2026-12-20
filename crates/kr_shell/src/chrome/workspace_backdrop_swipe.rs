//! Neighbouring workspace backdrop shown while a horizontal swipe drags the
//! sidebar strip.
//!
//! The next space's gradient fades in over the active one in proportion to the
//! strip offset (`offset / strip width`), as the reference browser does with
//! its background opacity. Control ink stays on the active theme until the
//! browser publishes the switch. A committed preview hands its fraction and
//! rasters to the regular workspace blend; a released one fades back with the
//! strip's snap-back curve. Nothing is retained or animated once it settles.

use std::time::{Duration, Instant};

use gpui::{App, Entity};
use kr_core::{
    core::{geometry::Rect, ids::SpaceId},
    presentation::theme_gradient::ThemeGradient,
};
use kr_ui::tokens::motion::curves;

use super::{
    backdrop::sync_backdrop_surface,
    gradient_renderer::{GradientSurface, RenderedGradient},
};

/// Backdrop slots in the order of the session's backdrop regions: docked
/// sidebar, docked toolbar, sidebar reveal, toolbar reveal.
pub(crate) const SLOT_COUNT: usize = 4;

#[derive(Clone, Copy)]
struct Preview {
    target: SpaceId,
    gradient: ThemeGradient,
    texture: f32,
    fraction: f32,
    release: Option<(Instant, Duration)>,
    committed: bool,
}

impl Preview {
    fn sample(&self, now: Instant) -> (f32, bool) {
        let Some((started, duration)) = self.release else {
            return (self.fraction, false);
        };
        if duration.is_zero() {
            return (0.0, false);
        }
        let raw = (now.saturating_duration_since(started).as_secs_f32() / duration.as_secs_f32())
            .clamp(0.0, 1.0);
        let eased = curves::TAB_DRAG_SHIFT.evaluate(raw);
        (self.fraction * (1.0 - eased), raw < 1.0)
    }
}

/// One frame of the neighbouring backdrop for a surface.
pub(crate) struct SwipeLayer {
    pub(crate) frame: RenderedGradient,
    pub(crate) fraction: f32,
    pub(crate) texture: f32,
    pub(crate) running: bool,
}

/// Fraction and rasters handed to the workspace blend after a committed swipe.
pub(crate) struct SwipeHandoff {
    pub(crate) fraction: f32,
    pub(crate) frames: [Option<RenderedGradient>; SLOT_COUNT],
}

pub(crate) struct WorkspaceBackdropSwipe {
    preview: Option<Preview>,
    slots: [Entity<GradientSurface>; SLOT_COUNT],
}

impl WorkspaceBackdropSwipe {
    pub(crate) fn new(slots: [Entity<GradientSurface>; SLOT_COUNT]) -> Self {
        Self {
            preview: None,
            slots,
        }
    }

    pub(crate) const fn is_active(&self) -> bool {
        self.preview.is_some()
    }

    pub(crate) fn is_committed(&self) -> bool {
        self.preview.is_some_and(|preview| preview.committed)
    }

    /// Follows the strip offset toward `target`. Returns whether the shown
    /// state changed.
    pub(crate) fn track(
        &mut self,
        target: SpaceId,
        gradient: ThemeGradient,
        texture: f32,
        fraction: f32,
        cx: &mut App,
    ) -> bool {
        if let Some(preview) = self.preview.as_mut() {
            if preview.committed {
                return false;
            }
            if preview.target == target && preview.gradient == gradient {
                let changed = preview.release.is_some()
                    || (preview.fraction - fraction).abs() > f32::EPSILON
                    || (preview.texture - texture).abs() > f32::EPSILON;
                preview.fraction = fraction;
                preview.texture = texture;
                preview.release = None;
                return changed;
            }
        }
        self.clear_slots(cx);
        self.preview = Some(Preview {
            target,
            gradient,
            texture,
            fraction,
            release: None,
            committed: false,
        });
        true
    }

    /// Rasterizes the target gradient for each visible backdrop region.
    pub(crate) fn sync(
        &self,
        client: Rect,
        regions: [Rect; SLOT_COUNT],
        scale: f32,
        high_contrast: bool,
        cx: &mut App,
    ) {
        let Some(preview) = self.preview else {
            return;
        };
        for (slot, region) in self.slots.iter().zip(regions) {
            sync_backdrop_surface(
                slot,
                preview.gradient,
                client,
                region,
                scale,
                high_contrast,
                cx,
            );
        }
    }

    /// Freezes the preview once the gesture asks the browser for `target`.
    pub(crate) fn commit(&mut self, target: SpaceId, cx: &mut App) {
        match self.preview.as_mut() {
            Some(preview) if preview.target == target => {
                preview.committed = true;
                preview.release = None;
            }
            _ => self.clear(cx),
        }
    }

    /// Fades the preview back with the strip's snap-back timing.
    pub(crate) fn release(&mut self, duration: Duration, cx: &mut App) {
        if duration.is_zero() {
            self.clear(cx);
            return;
        }
        if let Some(preview) = self.preview.as_mut()
            && preview.release.is_none()
        {
            preview.release = Some((Instant::now(), duration));
        }
    }

    /// Takes the committed preview when the browser publishes `space`.
    pub(crate) fn take_handoff(
        &mut self,
        space: Option<SpaceId>,
        cx: &mut App,
    ) -> Option<SwipeHandoff> {
        let preview = self.preview?;
        let handoff = (preview.committed && Some(preview.target) == space).then(|| {
            let (fraction, _) = preview.sample(Instant::now());
            SwipeHandoff {
                fraction,
                frames: self.slots.each_ref().map(|slot| {
                    slot.read(cx)
                        .shown()
                        .filter(|frame| frame.coverage.gradient == preview.gradient)
                        .cloned()
                }),
            }
        });
        self.clear(cx);
        handoff
    }

    /// The neighbouring frame for slot `index`, if one is ready.
    pub(crate) fn layer(&self, index: usize, now: Instant, cx: &App) -> Option<SwipeLayer> {
        let preview = self.preview?;
        let (fraction, running) = preview.sample(now);
        if fraction <= 0.0 && !running {
            return None;
        }
        let frame = self
            .slots
            .get(index)?
            .read(cx)
            .shown()
            .filter(|frame| frame.coverage.gradient == preview.gradient)?
            .clone();
        Some(SwipeLayer {
            frame,
            fraction,
            texture: preview.texture,
            running,
        })
    }

    /// Drops a released preview whose fade has finished.
    pub(crate) fn settle(&mut self, cx: &mut App) -> bool {
        let done = self
            .preview
            .is_some_and(|preview| preview.release.is_some() && !preview.sample(Instant::now()).1);
        if done {
            self.clear(cx);
        }
        done
    }

    pub(crate) fn clear(&mut self, cx: &mut App) {
        self.preview = None;
        self.clear_slots(cx);
    }

    fn clear_slots(&self, cx: &mut App) {
        for slot in &self.slots {
            slot.update(cx, |surface, cx| surface.clear(cx));
        }
    }
}

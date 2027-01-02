//! Runs a compact reveal's slide on the compositor.
//!
//! The window draws its chrome in place once, and the compositor carries the
//! whole window in or out (`chrome_reveal.cpp:22-72` moves the island's visual
//! the same way). A slide that the compositor can't run, or that shares its
//! offset with the Library, is drawn frame by frame instead.

use std::{sync::Once, time::Duration};

use gpui::{CompositorMotion, CompositorMotionKey, Context, Pixels, Point, Task, Window, point};

use super::{
    reveal::{ChromeRevealState, RevealSample},
    reveal_material::RevealMaterial,
};

/// Intervals between the keys that stand in for the slide's curve.
const INTERVALS: u16 = 32;

/// A view that owns a reveal and its slide.
pub(crate) trait SlidingReveal: Sized + 'static {
    /// The clock both ways of drawing the slide follow.
    fn reveal(&self) -> &ChromeRevealState;
}

#[derive(Default)]
pub(crate) struct RevealSlide {
    /// The window holds this reveal and nothing else, so it may move as one.
    pub(crate) owns_window: bool,
    /// The window also draws what is under the bar, which has to stay where it
    /// is. Each frame draws the slide then.
    pub(crate) in_place: bool,
    /// The bar's native material, which the slide takes along.
    pub(crate) material: RevealMaterial,
    /// Wakes the view once the slide ends. Set only while the compositor has it.
    running: Option<Task<()>>,
    /// A transition started and hasn't been drawn yet.
    pending: bool,
    /// The window's surfaces may rest away from their place.
    displaced: bool,
    /// How far out the last frame drew the chrome itself.
    drawn: f32,
}

impl RevealSlide {
    /// Notes that the reveal started or reversed a transition.
    pub(crate) const fn restart(&mut self) {
        self.pending = true;
    }

    /// Whether the compositor runs the slide, so it needs no frames.
    pub(crate) const fn running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether the compositor can move this window's surfaces.
    pub(crate) fn has_compositor(&self, window: &Window) -> bool {
        self.owns_window && window.window_composition().is_some()
    }

    /// How far out to draw the chrome in this frame: `0.0` in place, `1.0` at
    /// `hidden`. `covered` is how far the Library pushes the sidebar out.
    pub(crate) fn draw<V: SlidingReveal>(
        &mut self,
        reveal: &ChromeRevealState,
        sample: RevealSample,
        covered: f32,
        hidden: Point<Pixels>,
        window: &Window,
        cx: &Context<V>,
    ) -> f32 {
        let started = std::mem::take(&mut self.pending);
        if !sample.visible {
            // The window is empty, so where its surfaces rest doesn't show.
            self.material.hide();
            self.running = None;
            self.drawn = 0.0;
            return 0.0;
        }
        if sample.animating && covered <= 0.0 {
            // Chrome that the last frame drew off its place stays with frames:
            // the compositor could move it before that frame is replaced.
            if started && !self.in_place && (self.running() || self.drawn.abs() < f32::EPSILON) {
                self.play(reveal, hidden, window, cx);
            }
            if self.running() && !self.in_place {
                self.drawn = 0.0;
                return 0.0;
            }
        }
        self.running = None;
        self.rest(window);
        self.drawn = 1.0 - sample.progress + covered;
        self.drawn
    }

    fn play<V: SlidingReveal>(
        &mut self,
        reveal: &ChromeRevealState,
        hidden: Point<Pixels>,
        window: &Window,
        cx: &Context<V>,
    ) {
        let interrupts = self.running.take().is_some();
        let Some(composition) = window.window_composition().filter(|_| self.owns_window) else {
            return;
        };
        let remaining = reveal.remaining();
        let keys = slide_keys(reveal, hidden);
        let motion = || CompositorMotion {
            keys: &keys,
            center: point(Pixels::ZERO, Pixels::ZERO),
            duration: remaining,
        };
        self.displaced = true;
        if let Err(error) = composition.play_window_motion(motion(), interrupts) {
            report_fallback(&error);
            return;
        }
        self.material.play_slide(&motion());
        self.running = Some(cx.spawn(async move |view, cx| {
            let mut left = remaining;
            while !left.is_zero() {
                cx.background_executor().timer(left).await;
                let next = view.update(cx, |view, cx| {
                    let left = view.reveal().remaining();
                    if left.is_zero() {
                        cx.notify();
                    }
                    left
                });
                left = next.unwrap_or(Duration::ZERO);
            }
        }));
    }

    /// Lets a material that began to show join the running slide.
    pub(crate) fn carry_material(&self, reveal: &ChromeRevealState, hidden: Point<Pixels>) {
        if self.running() {
            self.material.play_slide(&CompositorMotion {
                keys: &slide_keys(reveal, hidden),
                center: point(Pixels::ZERO, Pixels::ZERO),
                duration: reveal.remaining(),
            });
        }
    }

    /// Leaves the reveal to a motion that isn't a slide.
    pub(crate) fn stop(&mut self, window: &Window) {
        self.pending = false;
        self.running = None;
        self.drawn = 0.0;
        self.rest(window);
    }

    fn rest(&mut self, window: &Window) {
        if !std::mem::take(&mut self.displaced) {
            return;
        }
        self.material.stop_slide();
        if let Some(composition) = window.window_composition() {
            drop(
                composition
                    .stop_window_motion()
                    .inspect_err(|error| report_fallback(error)),
            );
        }
    }
}

/// The rest of the reveal's transition, as offsets from the chrome's place.
fn slide_keys(
    reveal: &ChromeRevealState,
    hidden: Point<Pixels>,
) -> [CompositorMotionKey; INTERVALS as usize + 1] {
    let remaining = reveal.remaining();
    let mut index = 0_u16;
    std::array::from_fn(|_| {
        let time = f32::from(index) / f32::from(INTERVALS);
        index += 1;
        CompositorMotionKey {
            time,
            offset: hidden * (1.0 - reveal.progress_in(remaining.mul_f32(time))),
            scale: 1.0,
            opacity: 1.0,
            rotation_degrees: 0.0,
        }
    })
}

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| log::warn!("chrome: drawing reveal slides frame by frame: {error}"));
}

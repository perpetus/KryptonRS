//! Where the hover card is on its way between tabs, and how opaque it is.
//!
//! One card follows the pointer from tab to tab instead of closing and opening
//! again. It is drawn in the corner of its window and the compositor carries it
//! to its place, so a busy interface can't make it stutter. Where there is no
//! compositor to do that, the card is drawn at each step of the way.

use std::{
    sync::Once,
    time::{Duration, Instant},
};

use gpui::{CompositorMotion, CompositorMotionKey, Pixels, Point, Window, point};
use kr_ui::{
    composition_layer::system_composition_enabled,
    tokens::{motion::curves, tabs::TAB_HOVER},
};

/// Intervals between the keys that stand in for the curves.
const INTERVALS: u16 = 32;
/// The shortest motion there is, for a card that jumps to its place.
const JUMP: Duration = Duration::from_millis(1);

#[derive(Clone, Copy)]
struct Clock {
    started: Instant,
    duration: Duration,
}

impl Clock {
    /// The eased part of the way, or `None` once it is over.
    fn eased(self, at: Instant) -> Option<f32> {
        let elapsed = at.saturating_duration_since(self.started);
        (elapsed < self.duration).then(|| {
            curves::TAB_PREVIEW.evaluate(elapsed.as_secs_f32() / self.duration.as_secs_f32())
        })
    }

    fn left(self, at: Instant) -> Duration {
        self.duration
            .saturating_sub(at.saturating_duration_since(self.started))
    }
}

#[derive(Clone, Copy)]
struct Slide {
    clock: Clock,
    /// How far the clock was when the card turned to another tab.
    skipped: f32,
}

pub(super) struct CardMotion {
    from: Point<Pixels>,
    to: Point<Pixels>,
    slide: Option<Slide>,
    opacity_from: f32,
    opacity_to: f32,
    fade: Option<Clock>,
    /// The compositor carries the card.
    compositor: bool,
    /// The compositor hasn't been told the last change yet.
    changed: bool,
    /// The next motion doesn't follow from where the card is on screen.
    fresh: bool,
}

impl CardMotion {
    /// A card that isn't shown yet. Has to run before the window's first frame.
    pub(super) fn new(window: &Window) -> Self {
        let mut this = Self {
            from: Point::default(),
            to: Point::default(),
            slide: None,
            opacity_from: 0.0,
            opacity_to: 0.0,
            fade: None,
            compositor: system_composition_enabled()
                && window
                    .enable_system_composition()
                    .inspect_err(|error| report_fallback(error))
                    .is_ok(),
            changed: true,
            fresh: true,
        };
        this.hand_over(window, Instant::now());
        this
    }

    /// Fades the card in at `place`.
    pub(super) fn appear(&mut self, place: Point<Pixels>, fade: Duration) {
        self.jump(place);
        self.opacity_from = 0.0;
        self.opacity_to = 0.0;
        self.fade = None;
        self.fresh = true;
        self.show(fade);
    }

    /// Slides the card to the `place` of another tab. A card that has most of
    /// its way still ahead turns without slowing down.
    pub(super) fn follow(&mut self, place: Point<Pixels>, slide: Duration) {
        let now = Instant::now();
        self.from = self.place(now);
        self.to = place;
        let running = self.slide.and_then(|slide| {
            let eased = slide.clock.eased(now)?;
            (eased <= TAB_HOVER.slide_turns_until).then_some(Slide {
                skipped: eased,
                ..slide
            })
        });
        self.slide = running.or_else(|| {
            (!slide.is_zero()).then_some(Slide {
                clock: Clock {
                    started: now,
                    duration: slide,
                },
                skipped: 0.0,
            })
        });
        self.changed = true;
    }

    /// Corrects the `place` the card goes to, or moves it there if it rests.
    pub(super) fn adjust(&mut self, place: Point<Pixels>) {
        if self.to == place {
            return;
        }
        let now = Instant::now();
        let progress = self.progress(now);
        if progress > TAB_HOVER.slide_turns_until {
            self.jump(place);
            return;
        }
        // The card is where it was, and arrives when it would have.
        let here = self.place(now);
        self.from = here + (here - place) * (progress / (1.0 - progress));
        self.to = place;
        self.changed = true;
    }

    /// Puts the card at `place`.
    pub(super) fn jump(&mut self, place: Point<Pixels>) {
        self.from = place;
        self.to = place;
        self.slide = None;
        self.changed = true;
    }

    /// Fades the card in, from wherever a fade had it.
    pub(super) fn show(&mut self, fade: Duration) {
        self.fade_to(1.0, fade);
    }

    /// Fades the card out and returns how long that takes.
    pub(super) fn leave(&mut self, fade: Duration) -> Duration {
        self.fade_to(0.0, fade);
        self.fade
            .map_or(Duration::ZERO, |clock| clock.left(Instant::now()))
    }

    fn fade_to(&mut self, opacity: f32, fade: Duration) {
        if (self.opacity_to - opacity).abs() < f32::EPSILON {
            return;
        }
        let now = Instant::now();
        let from = self.opacity(now);
        let duration = fade.mul_f32((opacity - from).abs());
        self.opacity_from = from;
        self.opacity_to = opacity;
        self.fade = (!duration.is_zero()).then_some(Clock {
            started: now,
            duration,
        });
        self.changed = true;
    }

    /// Takes the card out of sight at once, for a window that is hidden.
    pub(super) fn park(&mut self, window: &Window) {
        self.jump(self.to);
        self.opacity_from = 0.0;
        self.opacity_to = 0.0;
        self.fade = None;
        self.fresh = true;
        self.hand_over(window, Instant::now());
    }

    /// How far the card has come from the last tab, `1.0` at rest.
    pub(super) fn progress(&self, at: Instant) -> f32 {
        self.slide
            .and_then(|slide| {
                let eased = slide.clock.eased(at)?;
                Some(((eased - slide.skipped) / (1.0 - slide.skipped)).clamp(0.0, 1.0))
            })
            .unwrap_or(1.0)
    }

    fn place(&self, at: Instant) -> Point<Pixels> {
        self.from + (self.to - self.from) * self.progress(at)
    }

    fn opacity(&self, at: Instant) -> f32 {
        let eased = self.fade.and_then(|fade| fade.eased(at)).unwrap_or(1.0);
        self.opacity_from + (self.opacity_to - self.opacity_from) * eased
    }

    /// Where and how opaque to draw the card in this frame.
    pub(super) fn draw(&mut self, window: &Window, now: Instant) -> (Point<Pixels>, f32) {
        self.hand_over(window, now);
        if self.compositor {
            return (Point::default(), 1.0);
        }
        if !self.left(now).is_zero() {
            window.request_animation_frame();
        }
        (self.place(now), self.opacity(now))
    }

    fn left(&self, at: Instant) -> Duration {
        let slide = self.slide.map(|slide| slide.clock.left(at));
        let fade = self.fade.map(|fade| fade.left(at));
        slide.max(fade).unwrap_or(Duration::ZERO)
    }

    /// Gives the rest of the way to the compositor.
    fn hand_over(&mut self, window: &Window, now: Instant) {
        if !self.compositor || !std::mem::take(&mut self.changed) {
            return;
        }
        let Some(composition) = window.window_composition() else {
            self.compositor = false;
            return;
        };
        let duration = self.left(now).max(JUMP);
        let mut index = 0_u16;
        let keys: [CompositorMotionKey; INTERVALS as usize + 1] = std::array::from_fn(|_| {
            let time = f32::from(index) / f32::from(INTERVALS);
            index += 1;
            let at = now + duration.mul_f32(time);
            CompositorMotionKey {
                time,
                offset: self.place(at),
                scale: 1.0,
                opacity: self.opacity(at),
                rotation_degrees: 0.0,
            }
        });
        let played = composition.play_window_motion(
            CompositorMotion {
                keys: &keys,
                center: point(Pixels::ZERO, Pixels::ZERO),
                duration,
            },
            !std::mem::take(&mut self.fresh),
        );
        if let Err(error) = played {
            report_fallback(&error);
            self.compositor = false;
            drop(composition.stop_window_motion());
        }
    }
}

fn report_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: Once = Once::new();
    LOGGED.call_once(|| log::warn!("tab_preview: drawing the card's way frame by frame: {error}"));
}

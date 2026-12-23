//! The panel's slide and width clocks. One entity drives both the panel and
//! the sidebar that fades beneath it, so they never disagree.

use std::time::{Duration, Instant};

use gpui::SpringState;
use kr_ui::tokens::library_panel::{
    PANEL_REST, PANEL_SPRING, PANEL_WIDTH_CURVE, PANEL_WIDTH_MS, SIDEBAR_FADE_RATE,
};

/// Longest step taken after a stalled frame, so the slide never skips ahead.
const MAX_STEP: Duration = Duration::from_millis(64);
/// A swipe that rested this long lets the panel go without any speed.
const HOLD_REST: Duration = Duration::from_millis(80);
/// Fastest speed a swipe hands to the slide, in panel widths per second.
const MAX_RELEASE_SPEED: f32 = 6.0;

#[derive(Clone, Copy, Debug)]
struct WidthTween {
    from: f32,
    elapsed_ms: f32,
}

/// Position of the panel (`0.0` closed, `1.0` open) and its shown width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LibraryMotion {
    slide: SpringState,
    open: bool,
    sliding: bool,
    /// A swipe is holding the panel.
    held: bool,
    width: f32,
    tween: Option<WidthTween>,
    last: Option<Instant>,
}

impl Default for LibraryMotion {
    fn default() -> Self {
        Self {
            slide: SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            open: false,
            sliding: false,
            held: false,
            width: 0.0,
            tween: None,
            last: None,
        }
    }
}

impl LibraryMotion {
    /// Retargets the slide, keeping its velocity. Returns whether it changed.
    pub(crate) fn set_open(&mut self, open: bool, animate: bool) -> bool {
        if self.open == open {
            return false;
        }
        self.open = open;
        self.tween = None;
        self.start_slide(animate);
        true
    }

    fn start_slide(&mut self, animate: bool) {
        if std::mem::take(&mut self.held)
            && self.last.is_none_or(|last| last.elapsed() >= HOLD_REST)
        {
            self.slide.velocity = 0.0;
        }
        if animate {
            if !self.sliding {
                self.last = None;
            }
            self.sliding = true;
        } else {
            self.rest_slide();
        }
    }

    /// Puts a closed panel where a swipe holds it, and notes how fast it moves
    /// so that letting go carries on smoothly.
    pub(crate) fn hold(&mut self, progress: f32, now: Instant) {
        let elapsed = self
            .last
            .filter(|_| self.held)
            .map(|last| now.saturating_duration_since(last).as_secs_f32());
        let velocity = match elapsed {
            Some(seconds) if seconds < 0.001 => self.slide.velocity,
            Some(seconds) => {
                let speed = (progress - self.slide.position) / seconds;
                f32::midpoint(self.slide.velocity, speed)
                    .clamp(-MAX_RELEASE_SPEED, MAX_RELEASE_SPEED)
            }
            None => 0.0,
        };
        self.held = true;
        self.sliding = false;
        self.last = Some(now);
        self.slide = SpringState {
            position: progress,
            velocity,
        };
    }

    /// Lets a held panel slide to where it belongs. Returns whether it was
    /// held.
    pub(crate) fn release(&mut self, animate: bool) -> bool {
        let held = self.held;
        if held {
            self.start_slide(animate);
        }
        held
    }

    /// Moves to a new panel width. It eases only while the panel rests open.
    pub(crate) fn set_width(&mut self, width: f32, animate: bool) -> bool {
        if self.width.to_bits() == width.to_bits() {
            return false;
        }
        if animate && self.open && !self.sliding && self.width > 0.0 {
            self.tween = Some(WidthTween {
                from: self.shown_width(),
                elapsed_ms: 0.0,
            });
            self.last = None;
        } else {
            self.tween = None;
        }
        self.width = width;
        true
    }

    /// Steps both clocks. Returns whether another frame is needed.
    pub(crate) fn advance(&mut self, now: Instant, duration_scale: f32) -> bool {
        let step = self
            .last
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
            .min(MAX_STEP);
        self.last = Some(now);
        let seconds = if duration_scale > 0.0 {
            step.as_secs_f32() / duration_scale
        } else {
            f32::INFINITY
        };
        if self.sliding {
            if seconds.is_finite() {
                let target = self.target();
                self.slide = PANEL_SPRING.step(self.slide, target, seconds);
                let distance = (self.slide.position - target).abs() * self.width;
                // Below this speed the next frames move less than the rest
                // distance too.
                let speed = self.slide.velocity.abs() * self.width;
                if distance < PANEL_REST && speed < PANEL_REST * 60.0 {
                    self.rest_slide();
                }
            } else {
                self.rest_slide();
            }
        }
        if let Some(tween) = &mut self.tween {
            tween.elapsed_ms += seconds * 1000.0;
            if tween.elapsed_ms >= PANEL_WIDTH_MS {
                self.tween = None;
            }
        }
        self.moving()
    }

    fn rest_slide(&mut self) {
        self.slide = SpringState {
            position: self.target(),
            velocity: 0.0,
        };
        self.sliding = false;
    }

    const fn target(&self) -> f32 {
        if self.open { 1.0 } else { 0.0 }
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) const fn moving(&self) -> bool {
        self.sliding || self.tween.is_some()
    }

    /// Whether the panel is open or still sliding away.
    pub(crate) const fn visible(&self) -> bool {
        self.open || self.sliding || self.held
    }

    pub(crate) const fn progress(&self) -> f32 {
        self.slide.position
    }

    pub(crate) fn shown_width(&self) -> f32 {
        self.tween.map_or(self.width, |tween| {
            let eased = PANEL_WIDTH_CURVE.evaluate(tween.elapsed_ms / PANEL_WIDTH_MS);
            tween.from + (self.width - tween.from) * eased
        })
    }

    /// How far the sidebar beneath has faded and shrunk.
    pub(crate) fn sidebar_fade(&self) -> f32 {
        (self.slide.position * SIDEBAR_FADE_RATE).clamp(0.0, 1.0)
    }
}

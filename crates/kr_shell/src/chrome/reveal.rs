//! Compact-mode reveal animation state machine
//! (ported from `chrome_reveal.cpp:22-186`).
//!
//! Drives slide and clip/opacity transitions for revealed compact chrome using
//! KryptonUI's exact sampled sidebar spring (`COMPACT_SIDEBAR_SPRING`, 250 ms),
//! cubic-bezier hide (`COMPACT_EASING`, 150 ms), top slide (`COMPACT_TOP_SLIDE`,
//! 200 ms), and vertical toolbar clip (`COMPACT_TOOLBAR`, 150 ms). Stops
//! cleanly on completion so idle CPU stays zero.

use std::time::{Duration, Instant};

use kr_ui::tokens::{
    chrome::COMPACT,
    motion::{
        MotionTokens,
        curves::{COMPACT_EASING, COMPACT_SIDEBAR_SPRING, COMPACT_TOOLBAR, COMPACT_TOP_SLIDE},
        evaluate_samples,
    },
};

/// Reveal animation style (`ChromeReveal::Motion` in `chrome_reveal.hpp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RevealMotion {
    /// Sidebar slides in with `COMPACT_SIDEBAR_SPRING` (250 ms) and hides with
    /// `COMPACT_EASING` (150 ms).
    SidebarSlide,
    /// Docked sidebar slides in and out with `COMPACT_EASING` (150 ms).
    DockSlide,
    /// Horizontal compact top bar slides vertically with `COMPACT_TOP_SLIDE` (200 ms).
    TopSlide,
    /// Vertical compact toolbar clips bottom edge & fades with `COMPACT_TOOLBAR` (150 ms).
    Clip,
}

/// Snapshot sampled for one frame of a compact reveal surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RevealSample {
    /// `0.0` = completely hidden, `1.0` = fully revealed (may overshoot slightly
    /// on `SidebarSlide` show spring, matching `COMPACT_SIDEBAR_SPRING`).
    pub(crate) progress: f32,
    /// Visual opacity (`1.0` for slide motions, `0.0..=1.0` for `Clip`).
    pub(crate) opacity: f32,
    /// Whether the surface should still be painted (true while revealed or hiding).
    pub(crate) visible: bool,
    /// Whether another animation frame is required.
    pub(crate) animating: bool,
}

/// Retained state for one compact reveal surface (`SidebarReveal` or `ToolbarReveal`).
#[derive(Clone, Debug)]
pub(crate) struct ChromeRevealState {
    motion: RevealMotion,
    target_visible: bool,
    from: f32,
    to: f32,
    started_at: Option<Instant>,
    duration_secs: f32,
}

impl ChromeRevealState {
    pub(crate) const fn new(motion: RevealMotion) -> Self {
        Self {
            motion,
            target_visible: false,
            from: 0.0,
            to: 0.0,
            started_at: None,
            duration_secs: 0.0,
        }
    }

    /// Updates whether the reveal is open, starting or reversing the transition.
    ///
    /// `covered` is how far the Library has pushed an open reveal back out. A
    /// reveal that closes starts from the part still showing and ignores the
    /// Library from then on, so it never comes back in on its way out.
    pub(crate) fn set_revealed(
        &mut self,
        revealed: bool,
        motion: RevealMotion,
        covered: f32,
        animate: bool,
        duration_scale: f32,
    ) -> bool {
        let motion_changed = self.motion != motion;
        if motion_changed {
            self.motion = motion;
        }
        if !motion_changed && self.target_visible == revealed {
            return false;
        }

        let current = match (self.target_visible, revealed) {
            (true, false) => (self.raw_progress() - covered).max(0.0),
            (false, true) => self.raw_progress() + covered,
            _ => self.raw_progress(),
        };
        self.target_visible = revealed;
        let target = if revealed { 1.0 } else { 0.0 };
        let hidden = !revealed && current <= 0.0;

        if !animate || hidden || duration_scale <= 0.0 {
            self.from = target;
            self.to = target;
            self.started_at = None;
            self.duration_secs = 0.0;
            return true;
        }

        let base_ms = match (motion, revealed) {
            (RevealMotion::TopSlide, _) => COMPACT.top_slide_ms,
            (RevealMotion::SidebarSlide, true) => COMPACT.sidebar_show_ms,
            (RevealMotion::SidebarSlide, false)
            | (RevealMotion::DockSlide | RevealMotion::Clip, _) => MotionTokens::KRYPTON.compact_ms,
        };
        let duration_secs = (base_ms * duration_scale / 1000.0).max(0.0);
        if duration_secs <= 0.0 {
            self.from = target;
            self.to = target;
            self.started_at = None;
            self.duration_secs = 0.0;
            return true;
        }

        self.from = current;
        self.to = target;
        self.started_at = Some(Instant::now());
        self.duration_secs = duration_secs;
        true
    }

    /// Ends a running transition where it was going.
    pub(crate) const fn finish(&mut self) {
        self.from = self.to;
        self.started_at = None;
    }

    /// Whether the reveal is open or opening.
    pub(crate) const fn is_revealed(&self) -> bool {
        self.target_visible
    }

    /// Samples the reveal progress for the current frame and stops animation
    /// when `elapsed >= duration`.
    pub(crate) fn sample(&mut self) -> RevealSample {
        let (progress, animating) = if let Some(started) = self.started_at {
            if self.remaining().is_zero() {
                self.from = self.to;
                self.started_at = None;
                (self.to, false)
            } else {
                let t = (started.elapsed().as_secs_f32() / self.duration_secs).clamp(0.0, 1.0);
                let eased = self.ease(t);
                (self.from + (self.to - self.from) * eased, true)
            }
        } else {
            (self.to, false)
        };

        let visible = self.target_visible || animating;
        let opacity = match self.motion {
            RevealMotion::Clip => progress.clamp(0.0, 1.0),
            RevealMotion::SidebarSlide | RevealMotion::DockSlide | RevealMotion::TopSlide => {
                if visible {
                    1.0
                } else {
                    0.0
                }
            }
        };
        RevealSample {
            progress,
            opacity,
            visible,
            animating,
        }
    }

    /// How much of the running transition is left, or zero once it is over.
    pub(crate) fn remaining(&self) -> Duration {
        self.started_at.map_or(Duration::ZERO, |started| {
            Duration::from_secs_f32(self.duration_secs).saturating_sub(started.elapsed())
        })
    }

    /// Progress of the running transition after another `ahead`.
    pub(crate) fn progress_in(&self, ahead: Duration) -> f32 {
        let Some(started) = self.started_at else {
            return self.to;
        };
        if self.duration_secs <= 0.0 {
            return self.to;
        }
        let elapsed = started.elapsed() + ahead;
        let t = (elapsed.as_secs_f32() / self.duration_secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * self.ease(t)
    }

    fn raw_progress(&self) -> f32 {
        self.progress_in(Duration::ZERO)
    }

    fn ease(&self, t: f32) -> f32 {
        match (self.motion, self.target_visible) {
            (RevealMotion::SidebarSlide, true) => evaluate_samples(&COMPACT_SIDEBAR_SPRING, t),
            (RevealMotion::SidebarSlide, false) | (RevealMotion::DockSlide, _) => {
                COMPACT_EASING.evaluate(t)
            }
            (RevealMotion::TopSlide, _) => COMPACT_TOP_SLIDE.evaluate(t),
            (RevealMotion::Clip, _) => COMPACT_TOOLBAR.evaluate(t),
        }
    }
}

//! Host-style horizontal tab width animations (`200 ms`, quadratic `EASE_OUT`)
//! matching `TabContainer::AnimateViewTo` (`tab_container.cc:1169-1195`) and
//! `BoundsAnimator::tween_type_` (`bounds_animator.h:207`, `tween.cc:71-72`).
//!
//! Window resizes and drags snap immediately; only structural updates (tab
//! add/remove/active change/exiting closing mode) arm animations. The animator
//! allocates nothing per frame and reports `is_animating() == false` the frame
//! every entry finishes so idle CPU stays zero.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use kr_core::{core::ids::TabId, metrics::horizontal_tabs::TAB_MINIMUM_INACTIVE_WIDTH};

/// Host bounds animation duration (`tab_container.cc:1174`).
const TAB_BOUNDS_DURATION: Duration = Duration::from_millis(200);

/// Host `gfx::Tween::EASE_OUT` (`ui/gfx/animation/tween.cc:71-72`).
#[inline]
fn ease_out_quad(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv
}

#[derive(Clone, Copy, Debug)]
struct WidthAnim {
    start: f32,
    target: f32,
    current: f32,
    started_at: Option<Instant>,
}

/// Retains per-tab animated widths across frames.
#[derive(Default)]
pub(crate) struct TabWidthAnimator {
    entries: HashMap<TabId, WidthAnim>,
    seeded: bool,
    active_count: usize,
}

impl TabWidthAnimator {
    /// Whether any tab width animation is still running.
    #[must_use]
    pub(crate) const fn is_animating(&self) -> bool {
        self.active_count > 0
    }

    /// Returns the displayed width for `tab`, snapping if not yet tracked.
    #[must_use]
    pub(crate) fn width_for(&self, tab: TabId, fallback: f32) -> f32 {
        self.entries.get(&tab).map_or(fallback, |e| e.current)
    }

    /// Updates targets for the current regular tabs.
    ///
    /// When `animate` is `false` (initial load, resize, or active drag), every
    /// tab snaps immediately to its target width. When `animate` is `true`,
    /// tabs whose target changed animate over `200 ms EASE_OUT`, skipping tabs
    /// already heading to the same target (`tab_container.cc:1189-1191`).
    pub(crate) fn sync_targets(&mut self, targets: &[(TabId, f32)], animate: bool, now: Instant) {
        let should_animate = animate && self.seeded;
        self.seeded = true;

        self.entries
            .retain(|id, _| targets.iter().any(|(tid, _)| tid == id));

        let mut running = 0usize;
        for &(id, target) in targets {
            let entry = self.entries.entry(id).or_insert_with(|| {
                if should_animate {
                    let start = TAB_MINIMUM_INACTIVE_WIDTH.min(target);
                    WidthAnim {
                        start,
                        target,
                        current: start,
                        started_at: Some(now),
                    }
                } else {
                    WidthAnim {
                        start: target,
                        target,
                        current: target,
                        started_at: None,
                    }
                }
            });

            if (entry.target - target).abs() > 0.25 {
                if should_animate {
                    entry.start = entry.current;
                    entry.target = target;
                    entry.started_at = Some(now);
                } else {
                    entry.start = target;
                    entry.target = target;
                    entry.current = target;
                    entry.started_at = None;
                }
            } else if !should_animate && entry.started_at.is_some() {
                entry.start = target;
                entry.target = target;
                entry.current = target;
                entry.started_at = None;
            }

            if entry.started_at.is_some() {
                running += 1;
            }
        }
        self.active_count = running;
    }

    /// Advances all running animations to `now`. Returns `true` if any value
    /// changed during this tick.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if self.active_count == 0 {
            return false;
        }
        let duration_secs = TAB_BOUNDS_DURATION.as_secs_f32();
        let mut running = 0usize;
        let mut changed = false;

        for entry in self.entries.values_mut() {
            let Some(started_at) = entry.started_at else {
                continue;
            };
            let elapsed = now.saturating_duration_since(started_at).as_secs_f32();
            let raw_t = (elapsed / duration_secs).clamp(0.0, 1.0);
            if raw_t >= 1.0 {
                entry.current = entry.target;
                entry.start = entry.target;
                entry.started_at = None;
                changed = true;
            } else {
                let eased = ease_out_quad(raw_t);
                entry.current = entry.start + (entry.target - entry.start) * eased;
                running += 1;
                changed = true;
            }
        }
        self.active_count = running;
        changed
    }
}

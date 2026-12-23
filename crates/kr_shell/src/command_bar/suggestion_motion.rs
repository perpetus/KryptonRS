//! Presentation-only motion for new suggestion identities and the list height.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

use gpui::{AnyElement, IntoElement as _, SpringState, SubtreeTransform, point, px, transformed};
use kr_core::model::suggestions::{Suggestion, SuggestionKey};
use kr_ui::{Theme, tokens::motion::suggestion_replace as timing};

#[derive(Clone, Copy)]
pub(super) struct RowEntrance {
    pub(super) key: u64,
    starts: Option<Instant>,
}

impl RowEntrance {
    pub(super) fn wrap(
        self,
        row: AnyElement,
        now: Instant,
        duration: Duration,
        blur: bool,
    ) -> AnyElement {
        let Some(start) = self.starts else {
            return row;
        };
        if duration.is_zero() {
            return row;
        }
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= duration {
            return row;
        }
        let remaining = 1.0 - elapsed.as_secs_f32() / duration.as_secs_f32();
        let hidden = remaining.powi(3);
        let sigma = timing::BLUR * hidden;
        let row = transformed(
            row,
            SubtreeTransform {
                offset: point(px(0.0), px(timing::RISE * hidden)),
                opacity: 1.0 - hidden,
                ..SubtreeTransform::default()
            },
        )
        .paint_only();
        if blur && sigma > timing::BLUR_MIN {
            row.gaussian_blur(px(sigma)).into_any_element()
        } else {
            row.into_any_element()
        }
    }
}

#[derive(Default)]
pub(super) struct SuggestionMotion {
    active: HashMap<u64, Option<Instant>>,
    next: HashMap<u64, Option<Instant>>,
    occurrences: HashMap<SuggestionKey, u32>,
    rows: Vec<RowEntrance>,
    batch: Option<(u64, bool)>,
    last_start: Option<Instant>,
    height: SpringState,
    height_target: f32,
    last_height_step: Option<Instant>,
    height_pending: bool,
}

impl SuggestionMotion {
    pub(super) fn reset(&mut self) {
        self.active.clear();
        self.next.clear();
        self.occurrences.clear();
        self.rows.clear();
        self.batch = None;
        self.last_start = None;
        self.settle_height(0.0);
    }

    pub(super) fn update_rows(
        &mut self,
        batch: u64,
        clipboard: bool,
        suggestions: &[Suggestion],
        now: Instant,
        theme: &Theme,
        animate: bool,
    ) {
        if self.batch == Some((batch, clipboard)) {
            if !animate {
                self.settle_rows();
            }
            return;
        }
        self.batch = Some((batch, clipboard));
        self.next.clear();
        self.occurrences.clear();
        self.rows.clear();
        self.last_start = None;
        let stagger = theme.duration(timing::STAGGER.as_secs_f32() * 1000.0);
        let mut fresh = 0;
        let ids = clipboard
            .then_some(0)
            .into_iter()
            .chain(suggestions.iter().map(|row| {
                let identity = SuggestionKey::of(row);
                let occurrence = self.occurrences.entry(identity).or_default();
                let mut hash = DefaultHasher::new();
                (identity, *occurrence).hash(&mut hash);
                *occurrence += 1;
                hash.finish() | 1
            }));
        for key in ids {
            let starts = if animate {
                self.active.get(&key).copied().unwrap_or_else(|| {
                    let delay = stagger * fresh;
                    fresh += 1;
                    Some(now + delay)
                })
            } else {
                None
            };
            self.last_start = self.last_start.max(starts);
            self.next.insert(key, starts);
            self.rows.push(RowEntrance { key, starts });
        }
        std::mem::swap(&mut self.active, &mut self.next);
    }

    pub(super) fn row(&self, index: usize) -> Option<RowEntrance> {
        self.rows.get(index).copied()
    }

    pub(super) fn settle_rows(&mut self) {
        self.last_start = None;
        for row in &mut self.rows {
            row.starts = None;
        }
        for start in self.active.values_mut() {
            *start = None;
        }
    }

    pub(super) fn rows_running(&self, now: Instant, duration: Duration) -> bool {
        self.last_start.is_some_and(|start| now < start + duration)
    }

    pub(super) fn set_height(&mut self, target: f32, animate: bool) {
        if !animate {
            self.settle_height(target);
        } else if (self.height_target - target).abs() >= f32::EPSILON {
            self.height_target = target;
            self.height_pending = true;
        }
    }

    pub(super) const fn height(&self) -> f32 {
        self.height.position
    }

    pub(super) const fn height_running(&self) -> bool {
        self.height_pending
    }

    pub(super) fn advance_height(&mut self, now: Instant, animate: bool) {
        if !animate || timing::HEIGHT.is_settled(self.height, self.height_target, timing::REST) {
            self.settle_height(self.height_target);
            return;
        }
        let elapsed = self
            .last_height_step
            .replace(now)
            .map_or(Duration::ZERO, |last| {
                now.saturating_duration_since(last).min(timing::MAX_STEP)
            });
        self.height = timing::HEIGHT.step(self.height, self.height_target, elapsed.as_secs_f32());
    }

    fn settle_height(&mut self, target: f32) {
        self.height_target = target;
        self.height = SpringState {
            position: target,
            velocity: 0.0,
        };
        self.last_height_step = None;
        self.height_pending = false;
    }
}

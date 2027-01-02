//! Presentation-only motion of the suggestion rows and the list height.
//!
//! A row whose content changes keeps its place: the old content blurs out
//! while the new content comes in over it, so no row is ever empty between two
//! batches. Only the first rows of an empty list rise into it.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, IntoElement as _, ParentElement as _, SpringState, Styled as _, SubtreeTransform,
    div, point, px, transformed,
};
use kr_core::{
    model::{
        agent::ChatRow,
        suggestions::{Suggestion, SuggestionKey},
    },
    state::command_bar::CommandBarState,
};
use kr_ui::{
    Theme,
    tokens::motion::{launcher, suggestion_replace as timing},
};

/// What a row showed before its new content.
#[derive(Clone)]
pub(super) enum Before {
    /// Nothing, in a place that the list didn't have.
    Nothing,
    /// A row that waited for the first batch.
    Placeholder,
    /// Another row. It's kept here, because the change can outlast its batch.
    Row(Rc<Suggestion>),
}

/// One row's element key and its running change, if any.
#[derive(Clone)]
pub(super) struct RowMotion {
    pub(super) key: u64,
    starts: Option<Instant>,
    lasts: Duration,
    before: Before,
    rises: bool,
    /// Opacity and blur that the old content had when the change started.
    left_from: (f32, f32),
}

/// A change at one moment.
#[derive(Clone, Copy)]
pub(super) struct RowFrame {
    pub(super) rises: bool,
    arriving: f32,
    leaving: f32,
    sigma: f32,
}

impl RowMotion {
    pub(super) const fn before(&self) -> &Before {
        &self.before
    }

    const fn settled(key: u64) -> Self {
        Self {
            key,
            starts: None,
            lasts: Duration::ZERO,
            before: Before::Nothing,
            rises: false,
            left_from: (0.0, 0.0),
        }
    }

    pub(super) fn sample(&self, now: Instant) -> Option<RowFrame> {
        let start = self.starts?;
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= self.lasts {
            return None;
        }
        let left = (1.0 - elapsed.as_secs_f32() / self.lasts.as_secs_f32()).powi(3);
        let arriving = 1.0 - left;
        let (opacity, softness) = self.left_from;
        Some(RowFrame {
            rises: self.rises,
            arriving,
            leaving: opacity * left,
            sigma: if self.rises {
                timing::BLUR * left
            } else {
                // Softest halfway, where the two contents weigh the same.
                timing::REPLACE_BLUR * 4.0 * arriving * left + softness * left
            },
        })
    }
}

fn soften(content: AnyElement, sigma: f32, blur: bool) -> AnyElement {
    if blur && sigma > timing::BLUR_MIN {
        transformed(content, SubtreeTransform::default())
            .paint_only()
            .gaussian_blur(px(sigma))
            .into_any_element()
    } else {
        content
    }
}

fn faded(content: AnyElement, opacity: f32) -> AnyElement {
    transformed(
        content,
        SubtreeTransform {
            opacity,
            ..SubtreeTransform::default()
        },
    )
    .paint_only()
    .into_any_element()
}

impl RowFrame {
    /// Draws `row` rising into an empty list.
    pub(super) fn rise(self, row: AnyElement, blur: bool) -> AnyElement {
        let row = transformed(
            row,
            SubtreeTransform {
                offset: point(px(0.0), px(timing::RISE * (1.0 - self.arriving))),
                opacity: self.arriving,
                ..SubtreeTransform::default()
            },
        )
        .paint_only();
        if blur && self.sigma > timing::BLUR_MIN {
            row.gaussian_blur(px(self.sigma)).into_any_element()
        } else {
            row.into_any_element()
        }
    }

    /// Draws `new` coming in over `old`, both in the same place.
    pub(super) fn replace(
        self,
        old: Option<AnyElement>,
        new: AnyElement,
        blur: bool,
    ) -> AnyElement {
        let both = div()
            .relative()
            .size_full()
            .children(old.map(|old| div().absolute().inset_0().child(faded(old, self.leaving))))
            .child(faded(new, self.arriving));
        soften(both.into_any_element(), self.sigma, blur)
    }
}

/// Rows at the end of the replaced batch that the new batch has no place for.
#[derive(Clone)]
struct Leaving {
    rows: Range<usize>,
    starts: Instant,
    lasts: Duration,
}

/// Rows on their way out, and how visible they still are.
pub(super) struct LeavingFrame {
    pub(super) rows: Range<usize>,
    opacity: f32,
    sigma: f32,
}

impl LeavingFrame {
    pub(super) fn wrap(&self, rows: AnyElement, blur: bool) -> AnyElement {
        soften(faded(rows, self.opacity), self.sigma, blur)
    }
}

/// What the list showed at the last update.
#[derive(Clone, Copy)]
struct Listed {
    batch: u64,
    clipboard: bool,
    waiting: bool,
}

#[derive(Default)]
pub(super) struct SuggestionMotion {
    occurrences: HashMap<SuggestionKey, u32>,
    rows: Vec<RowMotion>,
    previous: Vec<RowMotion>,
    listed: Option<Listed>,
    leaving: Option<Leaving>,
    ends: Option<Instant>,
    height: SpringState,
    height_target: f32,
    last_height_step: Option<Instant>,
    height_pending: bool,
}

/// Whether the row shows the text being typed, which changes with every key.
/// Such a row follows the text at once.
fn follows_typing(old: &Suggestion, new: &Suggestion, text: &str) -> bool {
    if new.chat == Some(ChatRow::Search) {
        return old.chat == new.chat;
    }
    old.kind == new.kind
        && old.description == new.description
        && new.contents == text.trim()
        && (new.contents.starts_with(&old.contents) || old.contents.starts_with(&new.contents))
}

impl SuggestionMotion {
    pub(super) fn reset(&mut self) {
        self.occurrences.clear();
        self.rows.clear();
        self.previous.clear();
        self.listed = None;
        self.leaving = None;
        self.ends = None;
        self.settle_height(0.0);
    }

    pub(super) fn update_rows(
        &mut self,
        bar: &CommandBarState,
        clipboard: bool,
        now: Instant,
        theme: &Theme,
        animate: bool,
    ) {
        let next = Listed {
            batch: bar.suggestion_batch(),
            clipboard,
            waiting: bar.waiting_for_suggestions(),
        };
        let last = self.listed.replace(next);
        if last.is_some_and(|last| last.batch == next.batch && last.clipboard == clipboard) {
            if !animate {
                self.settle_rows();
            }
            return;
        }
        let duration = |time: Duration| theme.duration(time.as_secs_f32() * 1000.0);
        let replaced = bar.replaced_suggestions();
        // The state keeps one replaced batch. When it isn't the one on screen,
        // there is nothing to change from, and the rows show at once.
        let known = last.is_none_or(|last| next.batch.wrapping_sub(last.batch) == 1);
        let animate = animate && known;
        let old_prefix = usize::from(last.is_some_and(|last| last.clipboard));
        let waited = last.is_some_and(|last| last.waiting);
        let prefix = usize::from(clipboard);

        std::mem::swap(&mut self.rows, &mut self.previous);
        self.rows.clear();
        self.occurrences.clear();
        self.leaving = None;
        self.ends = None;
        let rises = !waited && self.previous.len() <= old_prefix;
        let mut changed = 0;
        for slot in 0..prefix + bar.display_suggestions().len() {
            let row = slot
                .checked_sub(prefix)
                .and_then(|index| bar.display_suggestions().get(index));
            let key = row.map_or(0, |row| {
                let identity = SuggestionKey::of(row);
                let occurrence = self.occurrences.entry(identity).or_default();
                let mut hash = DefaultHasher::new();
                (identity, *occurrence).hash(&mut hash);
                *occurrence += 1;
                hash.finish() | 1
            });
            if !animate {
                self.rows.push(RowMotion::settled(key));
                continue;
            }
            let earlier = self.previous.get(slot).filter(|_| !waited);
            let index = slot.checked_sub(old_prefix);
            let old = index.and_then(|index| replaced.get(index));
            let stays = match (row, old) {
                (None, _) => slot < old_prefix,
                (Some(new), Some(old)) => {
                    SuggestionKey::of(old) == SuggestionKey::of(new)
                        || follows_typing(old, new, &bar.text)
                }
                (Some(_), None) => false,
            };
            let running = earlier.and_then(|earlier| earlier.sample(now));
            // A change that has hardly begun goes on, and ends at the newest
            // row. A new change would leave the place empty when the text
            // changes faster than the rows can.
            let retargets = running.is_some_and(|frame| frame.arriving < 0.5);
            if let Some(earlier) = earlier.filter(|_| stays || retargets) {
                let earlier = RowMotion {
                    key,
                    ..earlier.clone()
                };
                self.push(earlier);
                continue;
            }
            let before = match (index, old) {
                (Some(index), _) if waited && index < usize::from(launcher::PLACEHOLDER_COUNT) => {
                    Before::Placeholder
                }
                (_, Some(old)) if earlier.is_some() => Before::Row(Rc::new(old.clone())),
                _ => Before::Nothing,
            };
            let left_from = running.map_or((1.0, 0.0), |frame| (frame.arriving, frame.sigma));
            let (lasts, stagger) = if rises {
                (timing::ENTER, timing::STAGGER)
            } else {
                (timing::REPLACE, timing::REPLACE_STAGGER)
            };
            self.push(RowMotion {
                key,
                starts: Some(now + duration(stagger) * changed),
                lasts: duration(lasts),
                before,
                rises,
                left_from,
            });
            changed += 1;
        }

        let first = self.rows.len().saturating_sub(old_prefix);
        if animate && !waited && self.previous.len() > self.rows.len() && first < replaced.len() {
            let lasts = duration(timing::REPLACE);
            self.leaving = Some(Leaving {
                rows: first..replaced.len(),
                starts: now,
                lasts,
            });
            self.ends = self.ends.max(Some(now + lasts));
        }
    }

    fn push(&mut self, row: RowMotion) {
        self.ends = self.ends.max(row.starts.map(|start| start + row.lasts));
        self.rows.push(row);
    }

    pub(super) fn row(&self, index: usize) -> Option<&RowMotion> {
        self.rows.get(index)
    }

    /// Rows of the replaced batch that still fade out below the list.
    pub(super) fn leaving(&self, now: Instant) -> Option<LeavingFrame> {
        let leaving = self.leaving.as_ref()?;
        let elapsed = now.saturating_duration_since(leaving.starts);
        if elapsed >= leaving.lasts {
            return None;
        }
        let left = (1.0 - elapsed.as_secs_f32() / leaving.lasts.as_secs_f32()).powi(3);
        Some(LeavingFrame {
            rows: leaving.rows.clone(),
            opacity: left,
            sigma: timing::REPLACE_BLUR * (1.0 - left),
        })
    }

    pub(super) fn settle_rows(&mut self) {
        self.leaving = None;
        self.ends = None;
        for row in &mut self.rows {
            row.starts = None;
        }
    }

    pub(super) fn rows_running(&self, now: Instant) -> bool {
        self.ends.is_some_and(|end| now < end)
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

//! Staggered sidebar shelf motion with unchanged row layout.
use std::time::{Duration, Instant};

use gpui::{Pixels, SubtreeTransform, point};
use kr_core::{core::ids::DownloadId, metrics::library::MAX_STACK_DOWNLOADS};
use kr_ui::{
    Theme,
    tokens::{
        library::DOWNLOAD_STACK,
        motion::{DOWNLOAD_ENTRY_KEYS, curves},
    },
};

#[derive(Clone, Copy)]
pub(super) struct ShelfClip {
    pub(super) started: Instant,
    pub(super) from: Pixels,
    pub(super) to: Pixels,
}

impl ShelfClip {
    pub(super) fn sample(self, theme: &Theme, now: Instant) -> (Pixels, bool) {
        let duration = theme.duration(DOWNLOAD_STACK.open_ms);
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= duration {
            return (self.to, false);
        }
        let fraction =
            curves::DOWNLOAD_SHELF_CLIP.evaluate(elapsed.as_secs_f32() / duration.as_secs_f32());
        (self.from + (self.to - self.from) * fraction, true)
    }
}

#[derive(Clone, Copy)]
struct Entry {
    id: DownloadId,
    motion: Option<RowMotion>,
}

#[derive(Clone, Copy)]
struct RowMotion {
    start: Instant,
    duration: Duration,
    opening: bool,
}

impl RowMotion {
    fn sample(self, now: Instant) -> SubtreeTransform {
        let elapsed = now.saturating_duration_since(self.start);
        let progress = if elapsed >= self.duration {
            1.0
        } else {
            piecewise(elapsed.as_secs_f32() / self.duration.as_secs_f32())
        };
        let visibility = if self.opening {
            progress
        } else {
            1.0 - progress
        };
        SubtreeTransform {
            offset: point(
                Pixels::ZERO,
                DOWNLOAD_STACK.entry_offset * (1.0 - visibility),
            ),
            opacity: visibility.clamp(0.0, 1.0),
            ..SubtreeTransform::default()
        }
    }
}

/// The four stable IDs in the current stack. A publication starts motion
/// only on newly inserted entries; progress updates preserve their clocks.
#[derive(Clone, Copy, Default)]
pub(super) struct ShelfEntries {
    rows: [Option<Entry>; MAX_STACK_DOWNLOADS],
}

impl ShelfEntries {
    pub(super) fn sync(
        &mut self,
        mut ids: impl Iterator<Item = DownloadId>,
        now: Instant,
        theme: &Theme,
        animate: bool,
    ) {
        let slots: [_; MAX_STACK_DOWNLOADS] = std::array::from_fn(|_| ids.next());
        let mut ids = slots.into_iter().rev().flatten();
        let mut rank = 0;
        let previous = self.rows;
        self.rows = std::array::from_fn(|_| {
            let id = ids.next_back()?;
            let current = previous.iter().flatten().find(|row| row.id == id);
            let motion = if !animate {
                None
            } else if let Some(current) = current {
                current.motion
            } else {
                let next = row_motion(now, theme, rank, true);
                rank += 1;
                Some(next)
            };
            Some(Entry { id, motion })
        });
    }

    pub(super) fn start(&mut self, open: bool, now: Instant, theme: &Theme, animate: bool) {
        for (rank, row) in self.rows.iter_mut().flatten().enumerate() {
            row.motion = animate.then(|| row_motion(now, theme, rank, open));
        }
    }

    pub(super) fn sample(&self, id: DownloadId, now: Instant) -> Option<SubtreeTransform> {
        let motion = self
            .rows
            .iter()
            .flatten()
            .find(|row| row.id == id)?
            .motion?;
        // A row that has left stays away until the last one has too.
        let entered = motion.opening && now >= motion.start + motion.duration;
        (!entered).then(|| motion.sample(now))
    }

    pub(super) fn running(&self, now: Instant) -> bool {
        self.rows.iter().flatten().any(|row| {
            row.motion
                .is_some_and(|motion| now < motion.start + motion.duration)
        })
    }
}

fn row_motion(now: Instant, theme: &Theme, rank: usize, opening: bool) -> RowMotion {
    let rank = f32::from(u8::try_from(rank).unwrap_or_default());
    let t = DOWNLOAD_STACK;
    RowMotion {
        start: now + theme.duration(t.entry_stagger_ms * rank),
        duration: theme.duration(t.entry_ms),
        opening,
    }
}

fn piecewise(fraction: f32) -> f32 {
    for &[left, right] in DOWNLOAD_ENTRY_KEYS.array_windows() {
        if fraction <= right.0 {
            let position = (fraction - left.0) / (right.0 - left.0);
            return left.1 + (right.1 - left.1) * position;
        }
    }
    1.0
}

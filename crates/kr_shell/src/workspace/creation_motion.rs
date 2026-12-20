//! The sidebar creation form's forward rise and reverse row exit.

use std::time::{Duration, Instant};

use gpui::{AnyElement, IntoElement, Pixels, SubtreeTransform, point, transformed};
use kr_ui::{
    Theme,
    tokens::{
        motion::{critical_spring, curves::SPACE_CREATION_ENTER},
        workspace::SPACE_CREATION,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Row {
    Heading,
    Description,
    Name,
    Profile,
    Container,
    Theme,
    Error,
    Submit,
    Cancel,
}

impl Row {
    const ALL: [Self; 9] = [
        Self::Heading,
        Self::Description,
        Self::Name,
        Self::Profile,
        Self::Container,
        Self::Theme,
        Self::Error,
        Self::Submit,
        Self::Cancel,
    ];
}

#[derive(Clone, Copy)]
pub(super) struct FormRows {
    pub(super) profile: bool,
    pub(super) container: bool,
    pub(super) error: bool,
}

impl FormRows {
    fn visible(self, row: Row) -> bool {
        match row {
            Row::Profile => self.profile,
            Row::Container => self.container,
            Row::Error => self.error,
            Row::Heading
            | Row::Description
            | Row::Name
            | Row::Theme
            | Row::Submit
            | Row::Cancel => true,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct FormMotion {
    rows: FormRows,
    start: Instant,
    period: Duration,
    stagger: Duration,
    exiting: bool,
}

impl FormMotion {
    pub(super) fn new(rows: FormRows, exiting: bool, theme: &Theme) -> Self {
        Self {
            rows,
            start: Instant::now(),
            period: theme.duration(if exiting {
                SPACE_CREATION.exit_ms
            } else {
                SPACE_CREATION_ENTER.period_ms
            }),
            stagger: theme.duration(SPACE_CREATION.stagger_ms),
            exiting,
        }
    }

    pub(super) fn duration(self) -> Duration {
        let count = Row::ALL
            .into_iter()
            .filter(|row| self.rows.visible(*row))
            .count();
        self.period + self.stagger * u32::try_from(count.saturating_sub(1)).unwrap_or_default()
    }

    pub(super) fn running(self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) < self.duration()
    }

    fn pose(self, row: Row, now: Instant) -> Option<SubtreeTransform> {
        let mut visible = Row::ALL.into_iter().filter(|row| self.rows.visible(*row));
        let rank = if self.exiting {
            visible.rev().position(|target| row == target)?
        } else {
            visible.position(|target| row == target)?
        };
        let delay = self.stagger * u32::try_from(rank).ok()?;
        let elapsed = now
            .saturating_duration_since(self.start)
            .saturating_sub(delay);
        let fraction = if elapsed >= self.period {
            1.0
        } else {
            critical_spring(elapsed.as_secs_f32() / self.period.as_secs_f32())
        };
        let shown = if self.exiting {
            1.0 - fraction
        } else {
            fraction
        };
        Some(SubtreeTransform {
            offset: point(Pixels::ZERO, SPACE_CREATION.offset * (1.0 - shown)),
            opacity: shown,
            ..SubtreeTransform::default()
        })
    }
}

pub(super) fn wrap(
    row: Row,
    element: impl IntoElement,
    motion: Option<FormMotion>,
    now: Instant,
) -> AnyElement {
    if let Some(pose) = motion.and_then(|motion| motion.pose(row, now)) {
        let sigma = if motion.is_some_and(|motion| motion.exiting) {
            SPACE_CREATION.exit_blur * (1.0 - pose.opacity)
        } else {
            Pixels::ZERO
        };
        transformed(element, pose)
            .gaussian_blur(sigma)
            .into_any_element()
    } else {
        element.into_any_element()
    }
}

/// The address row holds its layout until the exit finishes, but is disabled
/// as soon as creation starts.
#[derive(Default)]
pub(crate) struct AddressFade {
    hidden: bool,
    from: f32,
    started: Option<Instant>,
}

impl AddressFade {
    pub(crate) fn sample(
        &mut self,
        hidden: bool,
        animate: bool,
        theme: &Theme,
        now: Instant,
    ) -> (Option<f32>, bool) {
        let duration = if animate {
            theme.duration(SPACE_CREATION.address_fade_ms)
        } else {
            Duration::ZERO
        };
        if self.hidden != hidden {
            self.from = self.opacity(now, duration).0;
            self.hidden = hidden;
            self.started = (!duration.is_zero()).then_some(now);
        }
        let (opacity, running) = self.opacity(now, duration);
        if !running {
            self.started = None;
        }
        ((!hidden || running).then_some(opacity), running)
    }

    fn opacity(&self, now: Instant, duration: Duration) -> (f32, bool) {
        let target = if self.hidden {
            SPACE_CREATION.address_opacity
        } else {
            1.0
        };
        let Some(started) = self.started else {
            return (target, false);
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= duration {
            return (target, false);
        }
        let eased = critical_spring(elapsed.as_secs_f32() / duration.as_secs_f32());
        (self.from + (target - self.from) * eased, true)
    }
}

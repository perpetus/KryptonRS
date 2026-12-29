//! The preview's way out of its tile in the grid and back into it.

use std::time::{Duration, Instant};

use gpui::{Pixels, Point, Size, SubtreeTransform, point, px};
use kr_core::core::geometry::Rect;
use kr_ui::tokens::media_preview::{CARD_IN_AFTER, CARD_OUT_BY, MORPH_CURVE, PLAIN_SCALE};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Nothing is on screen until there is a picture.
    Waiting,
    Opening,
    Open,
    Closing,
}

/// One moment of the way. Each part goes from 0 to 1.
#[derive(Clone, Copy, Default)]
pub(super) struct Moment {
    /// From the tile to the middle of the window.
    pub(super) way: f32,
    /// How visible the card around the picture is.
    pub(super) card: f32,
    /// How visible the shade over the window is.
    pub(super) shade: f32,
    /// How visible a picture without a tile is.
    pub(super) plain: f32,
}

impl Moment {
    const OPEN: Self = Self {
        way: 1.0,
        card: 1.0,
        shade: 1.0,
        plain: 1.0,
    };

    fn towards(self, other: Self, part: Self) -> Self {
        let mix = |from: f32, to: f32, part: f32| from + (to - from) * part;
        Self {
            way: mix(self.way, other.way, part.way),
            card: mix(self.card, other.card, part.card),
            shade: mix(self.shade, other.shade, part.shade),
            plain: mix(self.plain, other.plain, part.plain),
        }
    }
}

pub(super) struct Morph {
    phase: Phase,
    from: Moment,
    started: Instant,
    duration: Duration,
}

impl Default for Morph {
    fn default() -> Self {
        Self {
            phase: Phase::Waiting,
            from: Moment::default(),
            started: Instant::now(),
            duration: Duration::ZERO,
        }
    }
}

impl Morph {
    pub(super) fn waiting(&self) -> bool {
        self.phase == Phase::Waiting
    }

    pub(super) fn open(&self) -> bool {
        self.phase == Phase::Open
    }

    fn turn(&mut self, phase: Phase, now: Instant, duration: Duration) {
        *self = Self {
            phase,
            from: self.at(now),
            started: now,
            duration,
        };
    }

    pub(super) fn start_opening(&mut self, now: Instant, duration: Duration) {
        self.turn(Phase::Opening, now, duration);
    }

    pub(super) fn start_closing(&mut self, now: Instant, duration: Duration) {
        self.turn(Phase::Closing, now, duration);
    }

    fn time(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            1.0
        } else {
            (now.duration_since(self.started).as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
        }
    }

    fn at(&self, now: Instant) -> Moment {
        let time = self.time(now);
        let way = MORPH_CURVE.evaluate(time);
        match self.phase {
            Phase::Waiting => Moment::default(),
            Phase::Open => Moment::OPEN,
            Phase::Opening => self.from.towards(
                Moment::OPEN,
                Moment {
                    way,
                    card: ((time - CARD_IN_AFTER) / (1.0 - CARD_IN_AFTER)).max(0.0),
                    shade: time,
                    plain: way,
                },
            ),
            Phase::Closing => {
                let gone = (time / CARD_OUT_BY).min(1.0);
                self.from.towards(
                    Moment::default(),
                    Moment {
                        way,
                        card: gone,
                        shade: gone,
                        plain: gone,
                    },
                )
            }
        }
    }

    /// The moment to draw, and whether another one follows.
    pub(super) fn sample(&mut self, now: Instant) -> (Moment, bool) {
        let over = self.time(now) >= 1.0;
        if over && self.phase == Phase::Opening {
            self.phase = Phase::Open;
        }
        let moving = !over && matches!(self.phase, Phase::Opening | Phase::Closing);
        (self.at(now), moving)
    }
}

/// Moves a layer as large as the window so that the picture at `shown` appears
/// on its way from `tile`.
pub(super) fn transform(
    way: f32,
    tile: Option<Rect>,
    shown: Rect,
    window: Size<Pixels>,
) -> SubtreeTransform {
    let mix = |from: f32, to: f32| from + (to - from) * way;
    let center = |rect: Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let (scale, from, to) = if let Some(tile) = tile.filter(|_| shown.width > 0.0) {
        (
            mix(tile.width / shown.width, 1.0),
            center(tile),
            center(shown),
        )
    } else {
        let middle = (
            f32::from(window.width) / 2.0,
            f32::from(window.height) / 2.0,
        );
        (mix(PLAIN_SCALE, 1.0), middle, middle)
    };
    let offset: Point<Pixels> = point(
        px(mix(from.0, to.0) - to.0 * scale),
        px(mix(from.1, to.1) - to.1 * scale),
    );
    SubtreeTransform {
        offset,
        scale,
        origin: point(0.0, 0.0),
        ..SubtreeTransform::default()
    }
}

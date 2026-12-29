//! Pointer moves over the page that nothing in the chrome can answer.
//!
//! A mouse reports hundreds of moves a second and each one used to look at
//! every reveal again. While none is open or waiting, a move only matters once
//! it reaches an edge that opens one.

use std::time::{Duration, Instant};

use kr_core::core::geometry::{Point, Rect};

use crate::platform::input::NativePoint;

/// How long an answer stands. Whatever changes a reveal asks for another look
/// by itself, so this only bounds what a missed change could cost.
const HOLDS_FOR: Duration = Duration::from_millis(100);

/// What the last look at the reveals found.
#[derive(Clone, Copy)]
pub(crate) struct PointerRest {
    /// The top left corner of the client area on the screen.
    pub(crate) origin: NativePoint,
    pub(crate) scale: f32,
    pub(crate) client: Rect,
    /// Where a reveal starts to answer.
    pub(crate) areas: [Rect; 5],
    pub(crate) found: Instant,
}

impl PointerRest {
    /// Whether a move to `screen` leaves every reveal as it is.
    #[expect(
        clippy::cast_precision_loss,
        reason = "screen coordinates fit an f32 exactly"
    )]
    pub(crate) fn covers(&self, screen: NativePoint) -> bool {
        let point = Point {
            x: (screen.x - self.origin.x) as f32 / self.scale,
            y: (screen.y - self.origin.y) as f32 / self.scale,
        };
        self.client.contains(point)
            && !self.areas.iter().any(|area| area.contains(point))
            && self.found.elapsed() < HOLDS_FOR
    }
}

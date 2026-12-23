//! Floating command launcher motion and pending-result geometry.

use std::{f32::consts::TAU, sync::LazyLock, time::Duration};

use gpui::{Pixels, SpringConfig, SpringState, px};

use super::PopupEntranceCurve;

const fn spring(period: f32, bounce: f32) -> SpringConfig {
    let omega = TAU / period;
    SpringConfig::new(omega * omega, 2.0 * (1.0 - bounce) * omega, 1.0)
}

const ARRIVE: SpringConfig = spring(0.3, 0.12);
const LEAVE: SpringConfig = spring(0.16, 0.0);
const REST: f32 = 0.001;

static ARRIVE_DURATION: LazyLock<Duration> =
    LazyLock::new(|| ARRIVE.settle_time(SpringState::default(), 1.0, REST));
static LEAVE_DURATION: LazyLock<Duration> =
    LazyLock::new(|| LEAVE.settle_time(SpringState::default(), 1.0, REST));

/// Sampled spring response and its unscaled duration.
#[must_use]
pub fn curve(opening: bool) -> (PopupEntranceCurve, Duration) {
    let (spring, duration) = if opening {
        (ARRIVE, *ARRIVE_DURATION)
    } else {
        (LEAVE, *LEAVE_DURATION)
    };
    (PopupEntranceCurve::Spring(spring, duration), duration)
}

/// Translation from the resting card position.
pub const DROP: Pixels = px(28.0);
/// Uniform scale at the hidden endpoint.
pub const HIDDEN_SCALE: f32 = 0.92;
/// Initial Gaussian standard deviation.
pub const BLUR: Pixels = px(18.0);
/// Cut off an imperceptibly small blur.
pub const BLUR_MIN: Pixels = px(0.05);
/// Maximum height of the scroll-edge feather.
pub const SCROLL_FADE: Pixels = px(24.0);
/// Number of placeholders before the first accepted response.
pub const PLACEHOLDER_COUNT: u8 = 3;
/// Length of a synchronized placeholder pulse.
pub const PULSE_MS: f32 = 1_400.0;
/// Number of discrete pulse steps in one unscaled cycle.
pub const PULSE_STEPS: usize = 42;
/// Height of each placeholder text bar.
pub const PLACEHOLDER_STROKE: Pixels = px(10.0);

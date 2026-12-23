//! The address text's lift while a page loads, and the bar beneath it
//! (`chrome_header.cpp:909-934`).

use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Div, div, px, relative};
use kr_ui::{
    Theme,
    tokens::{motion::curves, settings::QUICK_WINDOW},
};

/// The bar's own track and corner, from the platform's progress bar.
const TRACK_HEIGHT: f32 = 1.0;
const INDICATOR_RADIUS: f32 = 1.5;

/// Slides between rest (0) and lifted (1), then stops asking for frames.
#[derive(Debug, Default)]
pub(super) struct LoadingLift {
    from: f32,
    target: f32,
    slide: Option<(Instant, Duration)>,
}

impl LoadingLift {
    /// The lift now, and whether it still moves. A zero `duration` jumps.
    pub(super) fn sample(&mut self, loading: bool, duration: Duration) -> (f32, bool) {
        let now = Instant::now();
        let target = if loading { 1.0 } else { 0.0 };
        let current = self.at(now);
        if duration.is_zero() {
            self.target = target;
            self.slide = None;
        } else if target.to_bits() != self.target.to_bits() {
            self.from = current;
            self.target = target;
            self.slide = Some((now, duration));
        }
        let lift = self.at(now);
        (lift, self.slide.is_some())
    }

    fn at(&mut self, now: Instant) -> f32 {
        let Some((started, duration)) = self.slide else {
            return self.target;
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= duration {
            self.slide = None;
            return self.target;
        }
        let time = elapsed.as_secs_f32() / duration.as_secs_f32();
        let eased = curves::QUICK_WINDOW_LOADING.evaluate(time);
        self.from + (self.target - self.from) * eased
    }
}

/// The determinate bar along the field's bottom edge.
pub(super) fn progress_bar(progress: f32, theme: &Theme) -> Div {
    div()
        .absolute()
        .left(QUICK_WINDOW.radius)
        .right(QUICK_WINDOW.radius)
        .bottom(QUICK_WINDOW.progress_inset)
        .h(QUICK_WINDOW.progress_height)
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .h(px(TRACK_HEIGHT))
                .bg(theme.palette.separator),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(relative(progress.clamp(0.0, 1.0)))
                .rounded(px(INDICATOR_RADIUS))
                .bg(theme.accent),
        )
}

//! Per-shell render timing and frame-budget accounting (`render_stats.hpp` / `render_stats.cpp`).

/// Hard per-frame UI-thread render budget in microseconds (`RenderStats::kBudget`).
pub const RENDER_BUDGET_US: u64 = 4_000;

/// Number of frames between periodic `KR_UI_STATS` summary logs (`RenderStats::kSummaryEvery`).
pub const RENDER_SUMMARY_EVERY: u32 = 120;

/// Periodic summary metrics returned every [`RENDER_SUMMARY_EVERY`] frames when `KR_UI_STATS` is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSummary {
    /// 1-based index of the first frame in the completed summary window.
    pub first_index: u64,
    /// 1-based index of the last frame in the completed summary window.
    pub last_index: u64,
    /// Number of frames aggregated in the completed window.
    pub frame_count: u32,
    /// Sum of frame durations in microseconds over the completed window.
    pub total_us: u128,
    /// Maximum single-frame duration in microseconds over the completed window.
    pub max_us: u64,
}

/// Output produced by [`RenderStats::record_micros`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderReport {
    /// When the recorded frame exceeded [`RENDER_BUDGET_US`], holds `(count, elapsed_us)`.
    pub over_budget: Option<(u64, u64)>,
    /// Populated once every [`RENDER_SUMMARY_EVERY`] frames when periodic summaries are enabled.
    pub summary: Option<RenderSummary>,
}

/// Tracks frame durations against [`RENDER_BUDGET_US`] and aggregates periodic summaries.
#[derive(Debug)]
pub struct RenderStats {
    periodic: bool,
    count: u64,
    window_count: u32,
    window_total_us: u128,
    window_max_us: u64,
}

impl RenderStats {
    /// Creates a new tracker; `periodic` enables [`RENDER_SUMMARY_EVERY`]-frame summaries.
    pub const fn new(periodic: bool) -> Self {
        Self {
            periodic,
            count: 0,
            window_count: 0,
            window_total_us: 0,
            window_max_us: 0,
        }
    }

    /// Total frames recorded so far.
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Records one completed frame duration in microseconds (`RenderStats::Record`).
    #[must_use]
    pub fn record_micros(&mut self, elapsed_us: u64) -> RenderReport {
        self.count = self.count.saturating_add(1);
        let over_budget = (elapsed_us > RENDER_BUDGET_US).then_some((self.count, elapsed_us));
        if !self.periodic {
            return RenderReport {
                over_budget,
                summary: None,
            };
        }

        self.window_count += 1;
        self.window_total_us += u128::from(elapsed_us);
        self.window_max_us = self.window_max_us.max(elapsed_us);

        let summary = if self.window_count == RENDER_SUMMARY_EVERY {
            let count_in_window = u64::from(self.window_count);
            let report = RenderSummary {
                first_index: self.count - count_in_window + 1,
                last_index: self.count,
                frame_count: self.window_count,
                total_us: self.window_total_us,
                max_us: self.window_max_us,
            };
            self.window_count = 0;
            self.window_total_us = 0;
            self.window_max_us = 0;
            Some(report)
        } else {
            None
        };

        RenderReport {
            over_budget,
            summary,
        }
    }
}

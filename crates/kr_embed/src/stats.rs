//! Per-shell render budget accounting and host log emission (`render_stats.cpp`).

#[cfg(feature = "embed-shell")]
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
#[cfg(feature = "embed-shell")]
use std::time::Duration;
use std::time::Instant;

use kr_core::core::env::env_flag;
#[cfg(feature = "embed-shell")]
use kr_core::state::render_stats::{RENDER_BUDGET_US, RenderStats};
use log::Level;

use crate::logging;

/// Cached per-process check for `KR_UI_STATS` (`env.hpp:12-15`).
pub(super) fn ui_stats_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| env_flag("KR_UI_STATS"))
}

/// Logs the synchronous `kr_ui_create` duration when `KR_UI_STATS` is enabled (`shell.cpp:45-49`).
pub(super) fn log_shell_creation(started: Instant) {
    if ui_stats_enabled() {
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        logging::write(Level::Info, &format!("shell creation: {elapsed_ms:.3} ms"));
    }
}

/// Per-shell frame timing shared across a shell's chrome surfaces.
#[cfg(feature = "embed-shell")]
pub(super) struct ShellRenderStats {
    stats: RefCell<RenderStats>,
    /// Accumulated ABI-driven update time (`apply_in_app` and `update_session_direct`)
    /// folded into the next drawn or presented frame of this shell. A pure ABI update
    /// that triggers no redraw remains in this accumulator until the next frame runs,
    /// and each chrome surface window's frame counts as one render. These timings are
    /// therefore strictly more inclusive than KryptonUI's `RenderNow` measurements,
    /// which exclude host-call store mutations (`shell.cpp:1219-1304`).
    pending_abi_elapsed: Cell<Duration>,
    first_frame_start: Cell<Option<Instant>>,
}

#[cfg(feature = "embed-shell")]
impl ShellRenderStats {
    pub(super) fn new(created_at: Instant) -> Self {
        let enabled = ui_stats_enabled();
        Self {
            stats: RefCell::new(RenderStats::new(enabled)),
            pending_abi_elapsed: Cell::new(Duration::ZERO),
            first_frame_start: Cell::new(enabled.then_some(created_at)),
        }
    }

    pub(super) fn add_abi_elapsed(&self, elapsed: Duration) {
        self.pending_abi_elapsed
            .set(self.pending_abi_elapsed.get().saturating_add(elapsed));
    }

    pub(super) fn record_frame(&self, frame_elapsed: Duration, visible: bool) {
        if visible && let Some(started) = self.first_frame_start.take() {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            logging::write(Level::Info, &format!("first frame: {elapsed_ms:.3} ms"));
        }

        let total = self
            .pending_abi_elapsed
            .take()
            .saturating_add(frame_elapsed);
        let elapsed_us = u64::try_from(total.as_micros()).unwrap_or(u64::MAX);
        let report = self.stats.borrow_mut().record_micros(elapsed_us);

        if let Some((count, us)) = report.over_budget {
            let ms = us as f64 / 1000.0;
            let budget_ms = RENDER_BUDGET_US as f64 / 1000.0;
            logging::write(
                Level::Warn,
                &format!("render #{count} took {ms:.2} ms (budget {budget_ms:.1} ms)"),
            );
        }

        if let Some(summary) = report.summary {
            let avg_ms = summary.total_us as f64 / 1000.0 / f64::from(summary.frame_count);
            let max_ms = summary.max_us as f64 / 1000.0;
            logging::write(
                Level::Info,
                &format!(
                    "renders {}..{}: avg {avg_ms:.3} ms, max {max_ms:.3} ms",
                    summary.first_index, summary.last_index,
                ),
            );
        }
    }
}

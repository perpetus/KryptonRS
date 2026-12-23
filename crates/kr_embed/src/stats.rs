//! Per-shell render budget accounting and host log emission (`render_stats.cpp`).

#[cfg(feature = "embed-shell")]
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
#[cfg(feature = "embed-shell")]
use std::time::Duration;
use std::time::Instant;

#[cfg(feature = "embed-shell")]
use gpui::FrameTiming;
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
    present_only: Cell<u64>,
    input_elapsed: Cell<Duration>,
    hover_elapsed: Cell<Duration>,
}

#[cfg(feature = "embed-shell")]
impl ShellRenderStats {
    pub(super) fn new(created_at: Instant) -> Self {
        let enabled = ui_stats_enabled();
        Self {
            stats: RefCell::new(RenderStats::new(enabled)),
            pending_abi_elapsed: Cell::new(Duration::ZERO),
            first_frame_start: Cell::new(enabled.then_some(created_at)),
            present_only: Cell::new(0),
            input_elapsed: Cell::new(Duration::ZERO),
            hover_elapsed: Cell::new(Duration::ZERO),
        }
    }

    pub(super) fn add_abi_elapsed(&self, elapsed: Duration) {
        self.pending_abi_elapsed
            .set(self.pending_abi_elapsed.get().saturating_add(elapsed));
    }

    pub(super) fn input_elapsed(&self, elapsed: Duration, hover: bool) {
        let bucket = if hover {
            &self.hover_elapsed
        } else {
            &self.input_elapsed
        };
        bucket.set(bucket.get().saturating_add(elapsed));
    }

    pub(super) fn record_frame(
        &self,
        surface: kr_shell::ChromeSurface,
        frame: FrameTiming,
        visible: bool,
    ) {
        if visible && let Some(started) = self.first_frame_start.take() {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            logging::write(Level::Info, &format!("first frame: {elapsed_ms:.3} ms"));
        }

        let abi = self.pending_abi_elapsed.take();
        let total = abi.saturating_add(frame.total);
        if frame.present_only {
            self.present_only
                .set(self.present_only.get().saturating_add(1));
        }
        let elapsed_us = u64::try_from(total.as_micros()).unwrap_or(u64::MAX);
        let report = self.stats.borrow_mut().record_micros(elapsed_us);

        if let Some((count, us)) = report.over_budget {
            let ms = us as f64 / 1000.0;
            let budget_ms = RENDER_BUDGET_US as f64 / 1000.0;
            logging::write(
                Level::Warn,
                &format!(
                    "render #{count} took {ms:.2} ms (budget {budget_ms:.1} ms) {surface:?}, present-only {}, ABI {:.2}, layout {:.2}, paint {:.2}, submit/present {:.2} ms",
                    frame.present_only,
                    millis(abi),
                    millis(frame.layout),
                    millis(frame.paint),
                    millis(frame.submit_and_present),
                ),
            );
        }

        if let Some(summary) = report.summary {
            let avg_ms = summary.total_us as f64 / 1000.0 / f64::from(summary.frame_count);
            let max_ms = summary.max_us as f64 / 1000.0;
            logging::write(
                Level::Info,
                &format!(
                    "renders {}..{}: avg {avg_ms:.3} ms, max {max_ms:.3} ms, present-only {}, input routing {:.2} ms, hover {:.2} ms",
                    summary.first_index,
                    summary.last_index,
                    self.present_only.take(),
                    millis(self.input_elapsed.take()),
                    millis(self.hover_elapsed.take()),
                ),
            );
        }
    }
}

#[cfg(feature = "embed-shell")]
fn millis(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

#[cfg(feature = "embed-shell")]
pub(super) struct InputTiming {
    pub(super) shell: crate::registry::ShellId,
    pub(super) started: Instant,
    pub(super) hover: bool,
}

#[cfg(feature = "embed-shell")]
impl Drop for InputTiming {
    fn drop(&mut self) {
        crate::spike::record_input_elapsed(self.shell, self.started.elapsed(), self.hover);
    }
}

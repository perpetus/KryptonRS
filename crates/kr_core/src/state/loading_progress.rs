use crate::core::ids::TabId;
use crate::metrics::loading_progress::MINIMUM_PROGRESS;
use crate::model::loading_progress::{LoadPhase, LoadProgressUpdate, LoadingProgressState};

/// Active-page progress, advanced by browser snapshots without a clock.
#[derive(Debug, Default)]
pub struct LoadingProgress {
    state: LoadingProgressState,
    next_session: u64,
    host_navigation: u64,
    host_terminal: bool,
    detailed: bool,
}

impl LoadingProgress {
    /// Clears current progress while retaining the session watermark.
    pub fn reset(&mut self, tab: Option<TabId>) {
        self.state = LoadingProgressState {
            tab,
            ..Default::default()
        };
        self.host_navigation = 0;
        self.host_terminal = false;
        self.detailed = false;
    }

    /// Latest progress visible to the presenter.
    #[must_use]
    pub const fn state(&self) -> &LoadingProgressState {
        &self.state
    }

    fn begin(&mut self) {
        self.next_session = self.next_session.wrapping_add(1).max(1);
        self.state.session = self.next_session;
        self.state.progress = MINIMUM_PROGRESS;
        self.state.phase = LoadPhase::Loading;
    }

    /// Uses coarse navigation state until detailed browser progress arrives.
    pub fn sync_navigation(
        &mut self,
        tab: Option<TabId>,
        loading: bool,
        new_navigation: bool,
        eligible: bool,
    ) {
        if self.state.tab != tab {
            self.reset(tab);
        }
        if tab.is_none() || !eligible {
            self.state.phase = LoadPhase::Idle;
            return;
        }
        if loading
            && ((new_navigation && (!self.detailed || self.state.phase != LoadPhase::Loading))
                || (self.state.phase == LoadPhase::Idle && !self.detailed))
        {
            self.begin();
            self.detailed = false;
        } else if !loading && self.state.phase == LoadPhase::Loading {
            self.state.phase = LoadPhase::Complete;
            self.state.progress = 1.0;
            if self.detailed {
                self.host_terminal = true;
            }
        }
    }

    /// Applies a detailed browser snapshot and reports a visual state change.
    #[must_use]
    pub fn update(&mut self, update: LoadProgressUpdate, eligible: bool) -> bool {
        if update.tab != self.state.tab
            || update.navigation_id == 0
            || !(0.0..=1.0).contains(&update.progress)
            || update.navigation_id < self.host_navigation
            || (update.navigation_id == self.host_navigation
                && self.host_terminal
                && update.loading)
        {
            return false;
        }
        let before = self.state;
        let next = update.navigation_id != self.host_navigation;
        self.state.enabled = update.enabled;
        if !eligible || update.same_document {
            self.host_navigation = update.navigation_id;
            self.host_terminal = !update.loading;
            self.state.phase = LoadPhase::Idle;
            self.detailed = true;
            return self.state != before;
        }
        if next && update.loading && (self.detailed || self.state.phase != LoadPhase::Loading) {
            self.begin();
        }
        self.host_navigation = update.navigation_id;
        self.detailed = true;
        self.host_terminal = !update.loading;
        if update.loading {
            self.state.phase = LoadPhase::Loading;
            self.state.progress = self
                .state
                .progress
                .max(update.progress)
                .max(MINIMUM_PROGRESS);
        } else {
            if self.state.phase == LoadPhase::Loading {
                self.state.phase = LoadPhase::Complete;
            }
            self.state.progress = 1.0;
        }
        self.state != before
    }
}

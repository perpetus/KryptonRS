//! The sync state behind its Settings page and its setup step.

use super::{Changes, Dirty, Store};
use crate::model::sync::SyncState;

impl Store {
    /// Sync as the browser last reported it, or `None` before its first report.
    #[must_use]
    pub const fn sync(&self) -> Option<&SyncState> {
        self.sync.as_ref()
    }

    /// Replaces the sync state with the browser's report.
    #[must_use]
    pub fn set_sync_state(&mut self, state: SyncState) -> Changes {
        if self.sync.as_ref() == Some(&state) {
            return Changes::EMPTY;
        }
        self.sync = Some(state);
        self.sync_changes()
    }

    /// Drops the recovery key once nothing shows it. The browser reports it
    /// again while the user still has to save it.
    #[must_use]
    pub fn forget_recovery_key(&mut self) -> Changes {
        let shown = self
            .sync
            .as_mut()
            .and_then(|state| state.recovery_key.take());
        if shown.is_none() {
            return Changes::EMPTY;
        }
        self.sync_changes()
    }

    fn sync_changes(&self) -> Changes {
        let changes = Changes::from(Dirty::Settings);
        if self.onboarding.open {
            changes | Dirty::Onboarding.into()
        } else {
            changes
        }
    }
}

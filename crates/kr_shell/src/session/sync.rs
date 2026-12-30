//! The session's side of sync: when the browser has to report it, and what the
//! user asked of it.

use std::rc::Rc;

use gpui::Context;
use kr_core::model::{settings::SettingsSection, sync::SyncAction};

use super::ShellSession;

impl ShellSession {
    /// Tells the browser when the Sync page or setup starts or stops showing
    /// sync. A recovery key doesn't stay in this window's state after that.
    pub(super) fn watch_sync(&mut self, cx: &mut Context<Self>) {
        let settings = self.store.settings();
        let shown = self.store.onboarding().open
            || (settings.open && settings.section == SettingsSection::Sync);
        let watched = shown && self.browser.can_sync();
        if std::mem::replace(&mut self.sync_watched, watched) == watched {
            return;
        }
        if !watched {
            let changes = self.store.forget_recovery_key();
            self.apply_changes(changes, cx);
        }
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.sync_visibility_changed(watched, cx));
    }

    /// Passes on what the user asked of sync. The outcome arrives as a new
    /// state. A request can hold a recovery key, so it never reaches the log.
    pub(crate) fn sync_action(&self, action: SyncAction, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Err(error) = browser.sync_action(&action, cx) {
                log::warn!("sync: the browser refused a request: {error:?}");
            }
        });
    }
}

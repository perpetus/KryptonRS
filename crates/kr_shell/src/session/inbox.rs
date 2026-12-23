//! Inbox previews: hover routing, the open request, and its options menu.

use std::{num::NonZeroU32, rc::Rc, time::SystemTime};

use gpui::Context;
use kr_core::{
    core::{geometry::Rect, ids::TabId, result::Result as CoreResult},
    model::{
        inbox::{InboxCommand, InboxPreview, InboxTab},
        menu::MenuKind,
        tabs::TabFlag,
    },
    presentation::menus::inbox::{InboxMenuLabels, inbox_menu, inbox_menu_command},
    state::store::MenuUpdate,
};
use kr_i18n::t;

use crate::{ShellSession, inbox::InboxHost};

/// Whole minutes, hours or days since a Unix time in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailAge {
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

/// How long ago `time_ms` was. Zero and earlier mean unknown.
pub(crate) fn mail_age(time_ms: i64) -> Option<MailAge> {
    let time = u64::try_from(time_ms).ok().filter(|&time| time != 0)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_millis();
    let elapsed = u64::try_from(now).ok()?.saturating_sub(time);
    let minutes = (elapsed + 30_000) / 60_000;
    Some(match minutes {
        0..60 => MailAge::Minutes(minutes),
        60..1440 => MailAge::Hours(minutes / 60),
        _ => MailAge::Days(minutes / 1440),
    })
}

impl ShellSession {
    /// Marks a tab as an inbox, or clears it.
    ///
    /// # Errors
    /// Fails for an unknown tab.
    pub fn set_tab_inbox(
        &mut self,
        tab: TabId,
        inbox: InboxTab,
        cx: &mut Context<Self>,
    ) -> CoreResult {
        let changes = self.store.set_tab_inbox(tab, inbox)?;
        self.apply_changes(changes, cx);
        Ok(())
    }

    /// Accepts the browser's reply for the open inbox.
    pub fn set_inbox_preview(
        &mut self,
        request: NonZeroU32,
        preview: InboxPreview,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.set_inbox_preview(request, preview);
        self.apply_changes(changes, cx);
    }

    /// Whether hovering `tab` shows its inbox. Split tabs keep the usual card.
    pub(crate) fn shows_inbox(&self, tab: TabId) -> bool {
        self.presented
            && self.store.inbox().available(tab)
            && self.store.multi_page().split_for_tab(tab).is_none()
            && self.store.tabs().find(tab).is_some_and(|tab| {
                tab.flags.has(TabFlag::Pinned) || tab.flags.has(TabFlag::Favorite)
            })
    }

    pub(crate) fn begin_inbox(&mut self, tab: TabId, cx: &mut Context<Self>) -> NonZeroU32 {
        let (request, changes) = self.store.begin_inbox(tab);
        self.apply_changes(changes, cx);
        request
    }

    /// Closes an inbox the browser has no answer for.
    pub fn close_inbox(&mut self, request: NonZeroU32, cx: &mut Context<Self>) {
        self.end_inbox(request, cx);
    }

    /// Notified while an inbox panel is open and once when it closes.
    pub fn inbox_signal(&self) -> gpui::Entity<crate::DirtySignal> {
        self.inbox_signal.clone()
    }

    pub(crate) fn end_inbox(&mut self, request: NonZeroU32, cx: &mut Context<Self>) {
        let changes = self.store.end_inbox(request);
        self.apply_changes(changes, cx);
    }

    /// Runs a command on the open inbox. Opening a page closes the panel.
    pub(crate) fn run_inbox_command(&mut self, command: InboxCommand, cx: &mut Context<Self>) {
        let Some(tab) = self.store.inbox().open().map(|open| open.tab) else {
            return;
        };
        let closes = match command {
            InboxCommand::Refresh | InboxCommand::UseAccount(_) => {
                self.store.expect_inbox_rows();
                false
            }
            InboxCommand::Enable => false,
            InboxCommand::Disable
            | InboxCommand::OpenInbox
            | InboxCommand::Compose
            | InboxCommand::OpenMessage(_) => true,
        };
        let browser = Rc::clone(&self.browser);
        let panel = closes.then(|| self.inbox_host.clone());
        cx.defer(move |cx| {
            if let Some(panel) = panel {
                panel.update(cx, InboxHost::dismiss);
            }
            browser.run_inbox_command(tab, &command, cx);
        });
    }

    /// Shows the panel's options menu at `anchor`, in frame-client DIPs.
    pub(crate) fn request_inbox_menu(&mut self, anchor: Rect, cx: &mut Context<Self>) {
        let Some(preview) = self
            .store
            .inbox()
            .open()
            .and_then(|open| open.preview.as_ref())
        else {
            return;
        };
        let updated = mail_age(preview.updated_at_ms).map(|age| {
            match age {
                MailAge::Minutes(0) => t!("inbox-updated-now"),
                MailAge::Minutes(count) => t!("inbox-updated-minutes", count = count),
                MailAge::Hours(count) => t!("inbox-updated-hours", count = count),
                MailAge::Days(count) => t!("inbox-updated-days", count = count),
            }
            .to_string()
        });
        let tab = preview.tab;
        let tree = inbox_menu(
            preview,
            InboxMenuLabels {
                updated,
                refresh: t!("inbox-refresh").to_string(),
                open: t!("inbox-open", provider = preview.provider.as_str()).to_string(),
                account: t!("inbox-account").to_string(),
                turn_off: t!("inbox-turn-off").to_string(),
            },
        );
        let update = self
            .store
            .request_menu(MenuKind::Inbox, tab.get(), anchor, false);
        let Some(request) = update.request else {
            return;
        };
        // This menu needs nothing from the browser.
        self.apply_menu_update(
            MenuUpdate {
                request: None,
                ..update
            },
            cx,
        );
        self.show_menu(request.id, tree, cx);
    }

    /// Runs a row of the options menu.
    pub(super) fn invoke_inbox_menu(&self, command_id: i32, cx: &mut Context<Self>) {
        let command = self
            .store
            .inbox()
            .open()
            .and_then(|open| open.preview.as_ref())
            .and_then(|preview| inbox_menu_command(command_id, preview));
        if let Some(command) = command {
            let session = cx.weak_entity();
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| session.run_inbox_command(command, cx)));
            });
        }
    }
}

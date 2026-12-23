//! Mail tabs and the inbox shown for a hovered one. Mail stays in memory only
//! while its panel is open.

use std::{collections::HashMap, num::NonZeroU32};

use crate::{
    core::ids::TabId,
    model::inbox::{InboxPreview, InboxStatus, InboxTab, InboxTabFlag},
};

/// The inbox behind the hover panel.
#[derive(Debug)]
pub struct OpenInbox {
    pub request: NonZeroU32,
    pub tab: TabId,
    /// Absent until the browser first replies.
    pub preview: Option<InboxPreview>,
    /// The user asked for new rows, so the next ones may replace a shown list.
    refreshing: bool,
}

/// Inbox state of one shell.
#[derive(Debug, Default)]
pub struct InboxState {
    tabs: HashMap<TabId, InboxTab>,
    open: Option<OpenInbox>,
    serial: u32,
}

impl InboxState {
    /// The mail tab's state, if `tab` is one.
    #[must_use]
    pub fn tab(&self, tab: TabId) -> Option<InboxTab> {
        self.tabs.get(&tab).copied()
    }

    /// Whether hovering `tab` shows its inbox.
    #[must_use]
    pub fn available(&self, tab: TabId) -> bool {
        self.tab(tab)
            .is_some_and(|inbox| inbox.flags.has(InboxTabFlag::Available))
    }

    /// Unread mail to name under a pinned tab's title, if any.
    #[must_use]
    pub fn unread(&self, tab: TabId) -> Option<u32> {
        self.tab(tab)
            .filter(|inbox| inbox.flags.has(InboxTabFlag::Enabled))
            .map(|inbox| inbox.unread)
            .filter(|&unread| unread != 0)
    }

    /// The inbox being shown or loaded.
    #[must_use]
    pub const fn open(&self) -> Option<&OpenInbox> {
        self.open.as_ref()
    }

    /// Sets or clears a tab's inbox. Returns whether its row changes.
    pub(super) fn set_tab(&mut self, tab: TabId, inbox: InboxTab) -> bool {
        let before = self.unread(tab);
        if inbox.flags.is_empty() {
            self.tabs.remove(&tab);
        } else {
            self.tabs.insert(tab, inbox);
        }
        self.unread(tab) != before
    }

    pub(super) fn forget_tab(&mut self, tab: TabId) {
        self.tabs.remove(&tab);
    }

    pub(super) fn begin(&mut self, tab: TabId) -> NonZeroU32 {
        let request = NonZeroU32::new(self.serial.wrapping_add(1)).unwrap_or(NonZeroU32::MIN);
        self.serial = request.get();
        self.open = Some(OpenInbox {
            request,
            tab,
            preview: None,
            refreshing: false,
        });
        request
    }

    pub(super) fn close(&mut self) -> bool {
        self.open.take().is_some()
    }

    pub(super) fn end(&mut self, request: NonZeroU32) -> bool {
        self.open.take_if(|open| open.request == request).is_some()
    }

    /// Lets the next reply replace a list the user is looking at.
    pub(super) fn expect_rows(&mut self) {
        if let Some(open) = &mut self.open {
            open.refreshing = true;
        }
    }

    /// Accepts a reply for the open request. A shown list stays as it is, so
    /// rows never move under the pointer.
    pub(super) fn receive(&mut self, request: NonZeroU32, mut preview: InboxPreview) -> bool {
        let Some(open) = self
            .open
            .as_mut()
            .filter(|open| open.request == request && open.tab == preview.tab)
        else {
            return false;
        };
        let loading = preview.status == InboxStatus::Loading;
        if let Some(shown) = open
            .preview
            .as_mut()
            .filter(|shown| !shown.messages.is_empty() && (loading || !open.refreshing))
        {
            preview.status = shown.status;
            preview.messages = std::mem::take(&mut shown.messages);
        } else if !loading {
            open.refreshing = false;
        }
        let changed = open.preview.as_ref() != Some(&preview);
        open.preview = Some(preview);
        changed
    }
}

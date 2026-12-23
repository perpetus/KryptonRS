//! Browser and hover events for inbox previews.

use std::num::NonZeroU32;

use crate::{
    core::{
        ids::TabId,
        result::{Error, ErrorCode, Result},
    },
    model::inbox::{InboxPreview, InboxTab},
    state::{
        inbox::InboxState,
        store::{Changes, Dirty, Store, change},
    },
};

impl Store {
    /// Mail tabs and the open inbox preview.
    #[must_use]
    pub const fn inbox(&self) -> &InboxState {
        &self.inbox
    }

    /// Marks a tab as an inbox, or clears it.
    ///
    /// # Errors
    /// Returns [`ErrorCode::NotFound`] for an unknown tab.
    pub fn set_tab_inbox(&mut self, tab: TabId, inbox: InboxTab) -> Result<Changes> {
        if self.tabs.find(tab).is_none() {
            return Err(Error::new(ErrorCode::NotFound, "Unknown tab"));
        }
        Ok(change(Dirty::Tabs, self.inbox.set_tab(tab, inbox)) | Dirty::Inbox.into())
    }

    /// Starts showing a tab's inbox. The browser replies to the returned request.
    #[must_use]
    pub fn begin_inbox(&mut self, tab: TabId) -> (NonZeroU32, Changes) {
        let changes = self.dismiss_preview() | Dirty::Inbox.into();
        (self.inbox.begin(tab), changes)
    }

    /// Drops the open inbox and its mail.
    #[must_use]
    pub fn end_inbox(&mut self, request: NonZeroU32) -> Changes {
        change(Dirty::Inbox, self.inbox.end(request))
    }

    /// Drops whichever inbox is open.
    pub(super) fn close_inbox(&mut self) -> Changes {
        change(Dirty::Inbox, self.inbox.close())
    }

    /// Accepts a reply for the open inbox.
    #[must_use]
    pub fn set_inbox_preview(&mut self, request: NonZeroU32, preview: InboxPreview) -> Changes {
        change(Dirty::Inbox, self.inbox.receive(request, preview))
    }

    /// Lets the next reply replace the list on screen.
    pub fn expect_inbox_rows(&mut self) {
        self.inbox.expect_rows();
    }
}

//! Unread mail shown when the user hovers a pinned mail tab or Essential.

use crate::core::{
    flags::{Flag, Flags},
    ids::TabId,
};

/// What the browser offers for one tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum InboxTabFlag {
    /// Hovering the tab shows its inbox.
    Available = 1 << 0,
    /// The user turned previews on.
    Enabled = 1 << 1,
}

impl Flag for InboxTabFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A mail tab. The unread count is zero when unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InboxTab {
    pub flags: Flags<InboxTabFlag>,
    pub unread: u32,
}

/// How far the browser got with a tab's mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxStatus {
    /// Ask before reading anything.
    Offer,
    Loading,
    Ready,
    SignIn,
    /// The rows may hold the last good result.
    Failed,
}

/// One unread message. Its text comes from mail and is shown as plain text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxMessage {
    /// The browser's handle for opening the message.
    pub id: String,
    pub sender: String,
    pub subject: String,
    pub snippet: String,
    /// Unix time in milliseconds, or zero when unknown.
    pub time_ms: i64,
}

/// A mail account signed in to the tab's session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxAccount {
    pub id: String,
    pub email: String,
    pub selected: bool,
}

/// The browser's reply for one hovered tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxPreview {
    pub tab: TabId,
    pub status: InboxStatus,
    /// The site's display name.
    pub provider: String,
    /// Unix time in milliseconds of the last good result, or zero.
    pub updated_at_ms: i64,
    /// Newest first.
    pub messages: Vec<InboxMessage>,
    pub accounts: Vec<InboxAccount>,
}

/// An action on a tab's inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InboxCommand {
    Enable,
    Disable,
    Refresh,
    OpenInbox,
    Compose,
    /// Carries [`InboxMessage::id`].
    OpenMessage(String),
    /// Carries [`InboxAccount::id`].
    UseAccount(String),
}

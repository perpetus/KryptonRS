//! What the assistant needs the user's answer for.

use crate::core::{
    flags::{Flag, Flags},
    ids::AgentRecordId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentRequestKind {
    /// An action on the page.
    Action = 0,
    /// Opening a site that isn't allowed yet.
    Navigation = 1,
    /// The user does the next step by hand.
    TakeOver = 2,
    /// The page that the first question shares.
    FirstContext = 3,
    /// Reading a site as the signed-in user.
    SignedInSite = 4,
    /// A program on this computer asks to use the browser.
    Connect = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentRequestFlag {
    /// The site shows what other people wrote.
    UserContent = 1 << 0,
    CanAlwaysAllow = 1 << 1,
    /// The target is marked on the page.
    Highlighted = 1 << 2,
    CanAllowInChat = 1 << 3,
}

impl Flag for AgentRequestFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// It waits until the browser removes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRequest {
    pub id: AgentRecordId,
    pub kind: AgentRequestKind,
    pub flags: Flags<AgentRequestFlag>,
    pub title: String,
    pub detail: String,
    /// The address, or the program's path.
    pub target: String,
    /// What is shared, or the code that the program shows too.
    pub preview: String,
    /// The program that asks. Nothing for the chat.
    pub connection: Option<AgentRecordId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentDecision {
    Deny = 0,
    AllowOnce = 1,
    AlwaysAllowSite = 2,
    AllowSiteInChat = 3,
}

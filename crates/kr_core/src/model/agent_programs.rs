//! The user's own agent programs: the card that hands a chat's task to one, and
//! the ones that use the browser now.

use crate::core::{
    flags::{Flag, Flags},
    ids::AgentRecordId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ProgramFlag {
    /// Krypton's tools are in the program's own settings.
    HasTools = 1 << 0,
    /// The browser can put them there.
    TakesTools = 1 << 1,
    /// It connects without a question.
    Allowed = 1 << 2,
    /// Its settings are being changed.
    Changing = 1 << 3,
    ChangeFailed = 1 << 4,
}

impl Flag for ProgramFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// An installed program that can take over a task, or use the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentProgram {
    pub id: AgentRecordId,
    pub name: String,
    /// Its mark, such as `claude`. Empty for none.
    pub icon: String,
    /// What the browser starts, in full.
    pub path: String,
    pub flags: Flags<ProgramFlag>,
    /// What it may do while it's allowed.
    pub access: ProgramAccess,
    /// Who signed it. Empty for nobody, and where the browser doesn't say.
    pub signer: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum HandOverFlag {
    /// The browser offers it by itself.
    Suggested = 1 << 0,
    Starting = 1 << 1,
    /// The program didn't start.
    Failed = 1 << 2,
}

impl Flag for HandOverFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The card in the shown chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandOver {
    pub id: AgentRecordId,
    pub flags: Flags<HandOverFlag>,
    /// The program to select first.
    pub program: Option<AgentRecordId>,
    /// Why the browser offers it. Empty when the user asked for the card.
    pub reason: String,
    /// What the program gets, word for word.
    pub task: String,
    /// Where it works, in full.
    pub folder: String,
    /// Empty when no such program is installed.
    pub programs: Vec<AgentProgram>,
}

/// What a program can do with the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ProgramAccess {
    /// Reads the tabs of the chat.
    Reads = 0,
    /// Controls the browser by itself, and asks before it sends, buys or
    /// deletes something.
    #[default]
    Acts = 1,
    /// Asks before each new site and tab too.
    Asks = 2,
}

impl ProgramAccess {
    /// From the least to the most.
    pub const ALL: [Self; 3] = [Self::Reads, Self::Asks, Self::Acts];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ConnectionFlag {
    Working = 1 << 0,
    /// It took over a chat's task.
    HandedOver = 1 << 1,
    /// It works in another window, which shows that.
    Elsewhere = 1 << 2,
}

impl Flag for ConnectionFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A program that uses the browser now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramConnection {
    pub id: AgentRecordId,
    pub flags: Flags<ConnectionFlag>,
    pub access: ProgramAccess,
    pub name: String,
    pub icon: String,
    pub path: String,
    /// What it does now, in a few words.
    pub activity: String,
}

impl ProgramConnection {
    /// Whether it works in this window right now.
    #[must_use]
    pub fn works_here(&self) -> bool {
        self.flags.has(ConnectionFlag::Working) && !self.flags.has(ConnectionFlag::Elsewhere)
    }
}

/// What the user does with the card, a program or a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramAction {
    /// Asks for the card. The task starts with what the user has typed.
    Offer(String),
    Start {
        card: AgentRecordId,
        program: AgentRecordId,
        access: ProgramAccess,
        task: String,
    },
    /// Keeps the task in the chat, which isn't asked again.
    Stay(AgentRecordId),
    ChooseFolder(AgentRecordId),
    Disconnect(AgentRecordId),
    /// The settings are on screen, and need the list.
    List,
    AddTools(AgentRecordId),
    RemoveTools(AgentRecordId),
    /// The program asks again the next time.
    Forget(AgentRecordId),
    SetAccess(AgentRecordId, ProgramAccess),
    SetConnectionAccess(AgentRecordId, ProgramAccess),
    /// For a program that isn't in the list.
    CopySetup,
}

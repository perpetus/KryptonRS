//! How much a chat may do before it asks the user. The browser checks it at
//! every step.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PermissionLevel {
    /// Reads and searches, and changes nothing.
    ReadOnly = 1,
    /// Asks before it opens a site or acts on a page.
    #[default]
    AskFirst = 2,
    /// Asks only before what can't be undone.
    Auto = 3,
    /// Asks only where a password or a payment is at stake.
    FullAccess = 4,
}

impl PermissionLevel {
    /// The most careful one first.
    pub const ALL: [Self; 4] = [Self::ReadOnly, Self::AskFirst, Self::Auto, Self::FullAccess];
}

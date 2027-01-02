//! Sync of settings, Spaces and Essentials, through a folder the user picked or
//! over the internet.
//!
//! The browser syncs and stores. This is the state it reports, what the user can
//! ask for, and which of that applies at a time.

pub mod account;

use std::fmt;

use crate::core::flags::{Flag, Flags};
use account::{AccountName, SyncAccount};

/// Whether this profile syncs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncStatus {
    #[default]
    Off,
    /// Being turned on, until that works or fails.
    SettingUp,
    On,
    /// Set up, but it can't go on without the user.
    Stopped,
}

/// Circumstances that change what the user can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SyncFlag {
    /// This profile can sync.
    Available = 1 << 0,
    /// Krypton services are off. The setup is kept, and nothing runs.
    ServicesOff = 1 << 1,
    Busy = 1 << 2,
    /// The chosen folder already holds synced data.
    FolderHasData = 1 << 3,
    /// Nobody has saved a recovery key.
    NoRecoveryKey = 1 << 4,
}

impl Flag for SyncFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Why sync couldn't start or go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncProblem {
    FolderMissing,
    /// No permission, or no room on the drive.
    FolderDenied,
    KeyMistyped,
    /// A key of other data, or one that was replaced.
    KeyWrong,
    /// Another device removed this one.
    Removed,
    Damaged,
    /// A newer version of Krypton wrote the data.
    TooNew,
    Failed,
    /// Some files haven't arrived in the folder yet.
    FilesMissing,
    Offline,
    SignInFailed,
    EmailMistyped,
    /// The link is too old, or was used before.
    EmailExpired,
    TooManyTries,
    /// There is no passkey, or it can't open data.
    PasskeyUnusable,
    /// The other device refused, or nobody answered.
    NotApproved,
}

/// A kind of data that can sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SyncItem {
    Settings = 1 << 0,
    Spaces = 1 << 1,
    Essentials = 1 << 2,
}

impl Flag for SyncItem {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Every kind of data that can sync, in display order.
pub const SYNC_ITEMS: [SyncItem; 3] = [SyncItem::Settings, SyncItem::Spaces, SyncItem::Essentials];

/// The key that opens the synced data on another device.
///
/// It's shown only where the user has to read or type it. Its `Debug` output
/// leaves the key out, so a logged state can't give it away.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(String);

impl RecoveryKey {
    /// Takes the key as shown or typed, or `None` when there is nothing in it.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    /// Takes typed sync words, however they are spaced.
    #[must_use]
    pub fn from_words(text: &str) -> Option<Self> {
        Self::new(&words(text).collect::<Vec<_>>().join(" "))
    }

    /// The sync words in order, or `None` for a key that isn't made of words.
    #[must_use]
    pub fn as_words(&self) -> Option<Vec<&str>> {
        let words: Vec<_> = words(&self.0).collect();
        (words.len() > 1).then_some(words)
    }

    /// The key itself. Never log, store or announce it.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

/// The words in what the user typed or pasted. Numbers in front of them, as in
/// a copied list, aren't part of it.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == '.')
        .filter(|word| word.chars().any(char::is_alphabetic))
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecoveryKey(..)")
    }
}

/// A device that syncs through the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncDevice {
    /// Opaque name of the device for the browser.
    pub id: String,
    pub name: String,
    pub this_device: bool,
}

/// What the user asks the browser to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncAction {
    /// The browser shows the system's folder picker.
    ChooseFolder,
    /// Starts new synced data in the chosen folder.
    Create(Flags<SyncItem>),
    /// Opens the data that the chosen folder already holds.
    Join {
        items: Flags<SyncItem>,
        key: RecoveryKey,
    },
    SyncNow,
    /// This device stops. Its data and the folder stay as they are.
    TurnOff,
    SetItems(Flags<SyncItem>),
    RemoveDevice(String),
    /// The old key works until [`Self::HideRecoveryKey`].
    NewRecoveryKey,
    CopyRecoveryKey,
    /// The browser asks where to save the file.
    SaveRecoveryKey,
    /// The user has saved the key.
    HideRecoveryKey,
    OpenFolder,
    /// Each way to sign in replaces the one before.
    SignInWithPasskey,
    SignInWithGoogle,
    SignInWithEmail(AccountName),
    /// Back to where the user chooses. Nothing was synced yet.
    CancelSignIn,
    /// Starts new synced data in the account, or without one.
    CreateOnline(Flags<SyncItem>),
    JoinWithWords {
        items: Flags<SyncItem>,
        words: RecoveryKey,
    },
    JoinWithPasskey(Flags<SyncItem>),
    /// Asks the user's other devices to let this one in.
    AskDevice(Flags<SyncItem>),
    StopAsking,
    /// Adds one that opens the data.
    AddPasskey,
    ApproveDevice {
        request: String,
        /// The one the user picked.
        number: u32,
    },
    DenyDevice(String),
    /// Deletes the account and the data on the server. All devices keep theirs.
    DeleteOnline,
}

/// What still keeps sync from being turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncNeed {
    /// Krypton services have to be on.
    Services,
    Folder,
    /// At least one kind of data.
    Items,
    /// The key of the data that the folder already holds.
    RecoveryKey,
}

/// Sync as the browser last reported it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncState {
    pub status: SyncStatus,
    pub flags: Flags<SyncFlag>,
    pub problem: Option<SyncProblem>,
    /// What syncs, or will once sync is on.
    pub items: Flags<SyncItem>,
    /// The chosen folder for display, or empty.
    pub folder: String,
    /// Unix time of the last complete sync.
    pub synced_at_ms: Option<i64>,
    /// Present only while the user has to save it.
    pub recovery_key: Option<RecoveryKey>,
    /// This device first, then by name.
    pub devices: Vec<SyncDevice>,
    /// `None` when this browser syncs through folders only.
    pub account: Option<SyncAccount>,
}

impl SyncState {
    /// Whether this profile can sync at all.
    #[must_use]
    pub fn available(&self) -> bool {
        self.flags.has(SyncFlag::Available)
    }

    /// Whether Krypton services are off, so that nothing here can run.
    #[must_use]
    pub fn services_off(&self) -> bool {
        self.flags.has(SyncFlag::ServicesOff)
    }

    /// Whether the browser is working on it right now.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.flags.has(SyncFlag::Busy) || self.status == SyncStatus::SettingUp
    }

    /// Whether this device belongs to synced data, running or stopped.
    #[must_use]
    pub const fn set_up(&self) -> bool {
        matches!(self.status, SyncStatus::On | SyncStatus::Stopped)
    }

    /// Whether turning sync on opens existing data, which takes its key.
    #[must_use]
    pub fn joins(&self) -> bool {
        !self.folder.is_empty() && self.flags.has(SyncFlag::FolderHasData)
    }

    /// Whether sync can run here: first-run setup asks about it only then.
    #[must_use]
    pub fn usable(&self) -> bool {
        self.available() && !self.services_off()
    }

    /// Whether the user can pick the folder. It stays as it is once sync is on.
    #[must_use]
    pub fn folder_editable(&self) -> bool {
        self.usable() && self.status == SyncStatus::Off
    }

    /// Whether the user can manage the devices and the recovery key now.
    #[must_use]
    pub fn manageable(&self) -> bool {
        self.usable() && self.status == SyncStatus::On
    }

    /// Whether someone still has to make and save a recovery key.
    #[must_use]
    pub fn needs_recovery_key(&self) -> bool {
        self.flags.has(SyncFlag::NoRecoveryKey) && self.recovery_key.is_none()
    }

    /// The first thing the user still has to do before sync can be turned on.
    #[must_use]
    pub fn need(&self, typed_key: &str) -> Option<SyncNeed> {
        if self.services_off() {
            Some(SyncNeed::Services)
        } else if self.folder.is_empty() {
            Some(SyncNeed::Folder)
        } else if self.items.is_empty() {
            Some(SyncNeed::Items)
        } else if self.joins() && typed_key.trim().is_empty() {
            Some(SyncNeed::RecoveryKey)
        } else {
            None
        }
    }

    /// The request that turns sync on, or `None` while that isn't possible.
    #[must_use]
    pub fn turn_on(&self, typed_key: &str) -> Option<SyncAction> {
        if !self.folder_editable() || self.busy() || self.need(typed_key).is_some() {
            return None;
        }
        if self.joins() {
            return RecoveryKey::new(typed_key).map(|key| SyncAction::Join {
                items: self.items,
                key,
            });
        }
        Some(SyncAction::Create(self.items))
    }

    /// The request that adds `item` to what syncs, or takes it out.
    #[must_use]
    pub fn with_item(&self, item: SyncItem, on: bool) -> SyncAction {
        let mut items = self.items;
        items.set(item, on);
        SyncAction::SetItems(items)
    }
}

//! Sync over the internet: who the user is, and how this device gets to the data.
//!
//! Signing in only names the user. The data opens with the sync words, a passkey
//! or the approval of another device.

use std::fmt;

use super::{RecoveryKey, SyncAction, SyncItem, SyncState, SyncStatus};
use crate::core::flags::{Flag, Flags};

/// A way to sync without a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SyncMethod {
    Passkey = 1 << 0,
    Google = 1 << 1,
    Email = 1 << 2,
    /// No account: the sync words name the data and open it.
    Words = 1 << 3,
}

impl Flag for SyncMethod {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// How far signing in is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    #[default]
    SignedOut,
    /// The system asks for the passkey.
    PasskeyOpen,
    /// The user signs in in a tab.
    GoogleOpen,
    /// Waits for the link in a message.
    EmailSent,
    SignedIn,
    /// Signed in, and another device has to approve this one.
    DeviceAsked,
}

/// What is known about the account's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AccountFlag {
    HasData = 1 << 0,
    /// One of its passkeys can open the data.
    HasPasskey = 1 << 1,
    /// Another device is there to approve this one.
    HasDevices = 1 << 2,
}

impl Flag for AccountFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The address or name of an account. Its `Debug` output leaves it out, so that
/// it doesn't end up in a log.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AccountName(String);

impl AccountName {
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(text.trim().to_owned())
    }

    /// Takes a typed address, or `None` for what can't be one. Whether it's
    /// real shows when the message arrives.
    #[must_use]
    pub fn from_typed(text: &str) -> Option<Self> {
        let text = text.trim();
        let (name, host) = text.rsplit_once('@')?;
        let is_address = !name.is_empty()
            && host.split('.').count() > 1
            && host.split('.').all(|label| !label.is_empty())
            && !text.contains(char::is_whitespace);
        is_address.then(|| Self(text.to_owned()))
    }

    /// The name itself, for display and for the browser. Never log it.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccountName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountName(..)")
    }
}

/// Another device that waits for approval on this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRequest {
    /// Opaque name of the request for the browser.
    pub id: String,
    pub device: String,
    /// The other device shows one of them. The browser knows which.
    pub numbers: [u32; 3],
}

/// The account side of sync as the browser last reported it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncAccount {
    /// What the user can choose now.
    pub methods: Flags<SyncMethod>,
    /// What is in use.
    pub method: Option<SyncMethod>,
    pub sign_in: SignIn,
    pub flags: Flags<AccountFlag>,
    /// What this device shows while another one has to approve it.
    pub number: u32,
    /// Empty when the browser doesn't know one.
    pub name: AccountName,
    pub request: Option<DeviceRequest>,
}

/// What setting up sync shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStep {
    /// This browser syncs through folders only.
    Folder,
    /// The user picks a way to sync.
    Choose,
    /// The user has to go on somewhere else.
    Elsewhere(SyncMethod),
    /// Signed in, and there is no data yet.
    Start,
    /// Signed in, and the data is still locked.
    Open,
    /// Another device has to approve this one.
    Asked,
}

impl SyncState {
    /// Which part of setting up applies now.
    #[must_use]
    pub fn setup_step(&self) -> SetupStep {
        let Some(account) = &self.account else {
            return SetupStep::Folder;
        };
        match account.sign_in {
            SignIn::SignedOut if account.methods.is_empty() => SetupStep::Folder,
            SignIn::SignedOut => SetupStep::Choose,
            SignIn::PasskeyOpen => SetupStep::Elsewhere(SyncMethod::Passkey),
            SignIn::GoogleOpen => SetupStep::Elsewhere(SyncMethod::Google),
            SignIn::EmailSent => SetupStep::Elsewhere(SyncMethod::Email),
            SignIn::SignedIn if account.flags.has(AccountFlag::HasData) => SetupStep::Open,
            SignIn::SignedIn => SetupStep::Start,
            SignIn::DeviceAsked => SetupStep::Asked,
        }
    }

    /// How the data syncs or will sync, or `None` for a folder.
    #[must_use]
    pub fn method(&self) -> Option<SyncMethod> {
        self.account.as_ref()?.method
    }

    /// Whether the key of the data is written as words.
    #[must_use]
    pub fn uses_words(&self) -> bool {
        self.method().is_some()
    }

    /// Whether this browser offers `method`.
    #[must_use]
    pub fn offers(&self, method: SyncMethod) -> bool {
        self.account
            .as_ref()
            .is_some_and(|account| account.methods.has(method))
    }

    #[must_use]
    pub fn account_has(&self, flag: AccountFlag) -> bool {
        self.account
            .as_ref()
            .is_some_and(|account| account.flags.has(flag))
    }

    /// Whether the user can start to sign in, or choose another way.
    #[must_use]
    pub fn can_sign_in(&self) -> bool {
        self.usable() && self.status == SyncStatus::Off && !self.busy()
    }

    /// Whether sync can be turned on over the internet now.
    #[must_use]
    pub fn ready_online(&self) -> bool {
        self.can_sign_in() && !self.items.is_empty()
    }

    /// Asks for a message with a link to the typed address.
    #[must_use]
    pub fn sign_in_with_email(&self, typed: &str) -> Option<SyncAction> {
        let address = AccountName::from_typed(typed).filter(|_| self.can_sign_in())?;
        Some(SyncAction::SignInWithEmail(address))
    }

    /// Opens existing data with the typed sync words.
    #[must_use]
    pub fn join_with_words(&self, typed: &str) -> Option<SyncAction> {
        let words = RecoveryKey::from_words(typed).filter(|_| self.ready_online())?;
        Some(SyncAction::JoinWithWords {
            items: self.items,
            words,
        })
    }

    /// The request that `make` builds from what should sync, if sync can start.
    #[must_use]
    pub fn turn_on_online(
        &self,
        make: impl FnOnce(Flags<SyncItem>) -> SyncAction,
    ) -> Option<SyncAction> {
        self.ready_online().then(|| make(self.items))
    }

    /// Whether the user can delete the data on the server.
    #[must_use]
    pub fn can_delete_online(&self) -> bool {
        let opens = self.setup_step() == SetupStep::Open && self.can_sign_in();
        self.usable() && self.method().is_some() && (self.set_up() || opens)
    }

    /// The device that waits for approval, while this one can give it.
    #[must_use]
    pub fn request(&self) -> Option<&DeviceRequest> {
        let request = self.account.as_ref()?.request.as_ref();
        request.filter(|_| self.manageable())
    }

    /// Whether a passkey that opens the data can be added.
    #[must_use]
    pub fn can_add_passkey(&self) -> bool {
        self.manageable()
            && self.offers(SyncMethod::Passkey)
            && self
                .method()
                .is_some_and(|method| method != SyncMethod::Words)
            && !self.account_has(AccountFlag::HasPasskey)
    }
}

//! Sync in the preview's browser: enough to see every state of the page and of
//! the setup step. Nothing is synced or stored.
//!
//! The first folder it picks is empty, and the next one already has data. A key
//! that starts with "x" doesn't belong to that data.
//!
//! Accounts work the same way: Google and email find an account that already has
//! data, and a passkey one that has none. "Send again" stands in for opening the
//! link, and asking another device succeeds when it's cancelled once and asked
//! again. A device waits for approval after the first "Sync now", and its number
//! is the middle one.

use std::cell::{Cell, RefCell};

use kr_core::{
    core::flags::Flags,
    model::sync::{
        RecoveryKey, SyncAction, SyncDevice, SyncFlag, SyncItem, SyncProblem, SyncState,
        SyncStatus,
        account::{AccountFlag, AccountName, DeviceRequest, SignIn, SyncAccount, SyncMethod},
    },
};

const SAMPLE_KEY: &str = "PREVIEW-0000-1111-2222-3333-4444-5555-6666-7777";
/// Made up; the real words come from the browser.
const SAMPLE_WORDS: &str = "amber river cloud stone maple north candle orbit velvet harbor \
     silver meadow lantern copper autumn island pepper violet garden thunder window marble forest \
     breeze";
/// 30 December 2026, 12:00 UTC.
const SAMPLE_TIME_MS: i64 = 1_798_632_000_000;

/// The sync state the preview's browser reports.
pub(crate) struct FakeSync {
    state: RefCell<SyncState>,
    picked: Cell<u32>,
    /// How often another device was asked.
    asked: Cell<u32>,
}

impl Default for FakeSync {
    fn default() -> Self {
        Self {
            state: RefCell::new(SyncState {
                flags: SyncFlag::Available.into(),
                items: Flags::from(SyncItem::Settings)
                    | SyncItem::Spaces.into()
                    | SyncItem::Essentials.into(),
                account: Some(account()),
                ..SyncState::default()
            }),
            picked: Cell::new(0),
            asked: Cell::new(0),
        }
    }
}

impl FakeSync {
    pub(crate) fn state(&self) -> SyncState {
        self.state.borrow().clone()
    }

    /// Does at once what the browser would take a moment for.
    pub(crate) fn act(&self, action: &SyncAction) {
        let mut state = self.state.borrow_mut();
        state.problem = None;
        match action {
            SyncAction::ChooseFolder => {
                let picked = self.picked.get();
                self.picked.set(picked.wrapping_add(1));
                let has_data = picked % 2 == 1;
                state.flags.set(SyncFlag::FolderHasData, has_data);
                let folder = if has_data {
                    "Cloud drive\\Krypton Sync"
                } else {
                    "Cloud drive\\New folder"
                };
                folder.clone_into(&mut state.folder);
            }
            SyncAction::Create(items) => {
                state.items = *items;
                state.recovery_key = RecoveryKey::new(SAMPLE_KEY);
                turn_on(&mut state);
            }
            SyncAction::Join { items, key } => {
                state.items = *items;
                if key.reveal().starts_with('x') {
                    state.problem = Some(SyncProblem::KeyWrong);
                } else {
                    turn_on(&mut state);
                }
            }
            SyncAction::SyncNow => {
                state.synced_at_ms = Some(SAMPLE_TIME_MS);
                if let Some(account) = &mut state.account
                    && account.method.is_some()
                {
                    account.request = Some(DeviceRequest {
                        id: "request".to_owned(),
                        device: "Tablet".to_owned(),
                        numbers: [402, 87, 951],
                    });
                }
            }
            SyncAction::TurnOff | SyncAction::DeleteOnline => {
                *state = SyncState {
                    flags: SyncFlag::Available.into(),
                    items: state.items,
                    account: Some(account()),
                    ..SyncState::default()
                };
            }
            SyncAction::SetItems(items) => state.items = *items,
            SyncAction::RemoveDevice(id) => state.devices.retain(|device| device.id != *id),
            SyncAction::NewRecoveryKey => state.recovery_key = new_key(&state),
            SyncAction::HideRecoveryKey => state.recovery_key = None,
            SyncAction::CopyRecoveryKey | SyncAction::SaveRecoveryKey | SyncAction::OpenFolder => {}
            SyncAction::SignInWithPasskey => {
                sign_in(&mut state, SyncMethod::Passkey, SignIn::SignedIn, "");
            }
            SyncAction::SignInWithGoogle => {
                sign_in(&mut state, SyncMethod::Google, SignIn::SignedIn, "");
                set_flags(&mut state, AccountFlag::HasData.into());
            }
            SyncAction::SignInWithEmail(address) => {
                let sent = state
                    .account
                    .as_ref()
                    .is_some_and(|account| account.sign_in == SignIn::EmailSent);
                if sent {
                    sign_in(
                        &mut state,
                        SyncMethod::Email,
                        SignIn::SignedIn,
                        address.reveal(),
                    );
                    set_flags(
                        &mut state,
                        Flags::from(AccountFlag::HasData)
                            | AccountFlag::HasPasskey.into()
                            | AccountFlag::HasDevices.into(),
                    );
                } else {
                    sign_in(
                        &mut state,
                        SyncMethod::Email,
                        SignIn::EmailSent,
                        address.reveal(),
                    );
                }
            }
            SyncAction::CancelSignIn => state.account = Some(account()),
            SyncAction::CreateOnline(items) => {
                state.items = *items;
                if let Some(account) = &mut state.account {
                    account.method.get_or_insert(SyncMethod::Words);
                    account.sign_in = SignIn::SignedIn;
                }
                state.recovery_key = new_key(&state);
                turn_on(&mut state);
            }
            SyncAction::JoinWithWords { items, words } => {
                state.items = *items;
                if words.reveal().starts_with('x') {
                    state.problem = Some(SyncProblem::KeyWrong);
                } else {
                    if let Some(account) = &mut state.account {
                        account.method.get_or_insert(SyncMethod::Words);
                        account.sign_in = SignIn::SignedIn;
                    }
                    turn_on(&mut state);
                }
            }
            SyncAction::JoinWithPasskey(items) => {
                state.items = *items;
                turn_on(&mut state);
            }
            SyncAction::AskDevice(items) => {
                state.items = *items;
                let asked = self.asked.get();
                self.asked.set(asked.wrapping_add(1));
                if asked == 0 {
                    if let Some(account) = &mut state.account {
                        account.sign_in = SignIn::DeviceAsked;
                        account.number = 87;
                    }
                } else {
                    turn_on(&mut state);
                }
            }
            SyncAction::StopAsking => {
                state.problem = Some(SyncProblem::NotApproved);
                if let Some(account) = &mut state.account {
                    account.sign_in = SignIn::SignedIn;
                }
            }
            SyncAction::AddPasskey => {
                if let Some(account) = &mut state.account {
                    account.flags.set(AccountFlag::HasPasskey, true);
                }
            }
            SyncAction::ApproveDevice { number, .. } => {
                close_request(&mut state);
                if *number == 87 {
                    state.devices.push(SyncDevice {
                        id: "new".to_owned(),
                        name: "Tablet".to_owned(),
                        this_device: false,
                    });
                }
            }
            SyncAction::DenyDevice(_) => close_request(&mut state),
        }
    }
}

/// Signed out, with every way to sync on offer.
fn account() -> SyncAccount {
    SyncAccount {
        methods: Flags::from(SyncMethod::Passkey)
            | SyncMethod::Google.into()
            | SyncMethod::Email.into()
            | SyncMethod::Words.into(),
        ..SyncAccount::default()
    }
}

fn sign_in(state: &mut SyncState, method: SyncMethod, sign_in: SignIn, name: &str) {
    state.account = Some(SyncAccount {
        method: Some(method),
        sign_in,
        name: AccountName::new(name),
        ..account()
    });
}

fn set_flags(state: &mut SyncState, flags: Flags<AccountFlag>) {
    if let Some(account) = &mut state.account {
        account.flags = flags;
    }
}

fn close_request(state: &mut SyncState) {
    if let Some(account) = &mut state.account {
        account.request = None;
    }
}

fn new_key(state: &SyncState) -> Option<RecoveryKey> {
    RecoveryKey::new(if state.uses_words() {
        SAMPLE_WORDS
    } else {
        SAMPLE_KEY
    })
}

fn turn_on(state: &mut SyncState) {
    state.status = SyncStatus::On;
    state.synced_at_ms = Some(SAMPLE_TIME_MS);
    state.devices = [("this", "Desktop"), ("other", "Laptop")]
        .map(|(id, name)| SyncDevice {
            id: id.to_owned(),
            name: name.to_owned(),
            this_device: id == "this",
        })
        .into();
}

//! Sync in the preview's browser: enough to see every state of the page and of
//! the setup step. Nothing is synced or stored.
//!
//! The first folder it picks is empty, and the next one already has data. A key
//! that starts with "x" doesn't belong to that data.

use std::cell::{Cell, RefCell};

use kr_core::model::sync::{
    RecoveryKey, SyncAction, SyncDevice, SyncFlag, SyncItem, SyncProblem, SyncState, SyncStatus,
};

const SAMPLE_KEY: &str = "PREVIEW-0000-1111-2222-3333-4444-5555-6666-7777";
/// 30 December 2026, 12:00 UTC.
const SAMPLE_TIME_MS: i64 = 1_798_632_000_000;

/// The sync state the preview's browser reports.
pub(crate) struct FakeSync {
    state: RefCell<SyncState>,
    picked: Cell<u32>,
}

impl Default for FakeSync {
    fn default() -> Self {
        Self {
            state: RefCell::new(SyncState {
                flags: SyncFlag::Available.into(),
                items: kr_core::core::flags::Flags::from(SyncItem::Settings)
                    | SyncItem::Spaces.into()
                    | SyncItem::Essentials.into(),
                ..SyncState::default()
            }),
            picked: Cell::new(0),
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
            SyncAction::SyncNow => state.synced_at_ms = Some(SAMPLE_TIME_MS),
            SyncAction::TurnOff => {
                *state = SyncState {
                    flags: SyncFlag::Available.into(),
                    items: state.items,
                    ..SyncState::default()
                };
            }
            SyncAction::SetItems(items) => state.items = *items,
            SyncAction::RemoveDevice(id) => state.devices.retain(|device| device.id != *id),
            SyncAction::NewRecoveryKey => state.recovery_key = RecoveryKey::new(SAMPLE_KEY),
            SyncAction::HideRecoveryKey => state.recovery_key = None,
            SyncAction::CopyRecoveryKey | SyncAction::SaveRecoveryKey | SyncAction::OpenFolder => {}
        }
    }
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

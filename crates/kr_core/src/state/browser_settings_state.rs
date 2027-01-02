use std::num::NonZeroU64;

use crate::core::{
    flags::Flags,
    ids::SearchEngineId,
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    browser_settings::{
        BrowserSetting, BrowserSettingValue, BrowserSettingsSnapshot, SettingsAction,
        SettingsControl,
    },
    settings::ShortcutCommand,
};

const SETTING_COUNT: usize = BrowserSetting::NewTabStart as usize + 1;
const CONTROL_MASK: u32 = (1 << (SettingsControl::Bangs as u32 + 1)) - 1;
const ACTION_MASK: u32 = (1 << (SettingsAction::Restart as u32 + 1)) - 1;

/// A pending operation tied to the settings window that submitted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsOperation<T> {
    pub request: NonZeroU64,
    pub value: T,
    pub open_serial: u32,
}

/// Browser snapshots, supported operations and pending settings edits.
#[derive(Debug)]
pub struct BrowserSettingsState {
    pub shortcuts: Vec<ShortcutCommand>,
    pub shortcuts_revision: u64,
    pub shortcuts_available: bool,
    pub sleep_available: bool,
    value: Option<BrowserSettingsSnapshot>,
    pub editable: bool,
    pub actionable: bool,
    pub default_actionable: bool,
    pub pending_engine: Option<SearchEngineId>,
    edits: [Option<SettingsOperation<BrowserSettingValue>>; SETTING_COUNT],
    pub action: Option<SettingsOperation<SettingsAction>>,
    next_request: NonZeroU64,
    pub revision: u64,
    pub error: bool,
}

impl Default for BrowserSettingsState {
    fn default() -> Self {
        Self {
            shortcuts: Vec::new(),
            shortcuts_revision: 0,
            shortcuts_available: false,
            sleep_available: false,
            value: None,
            editable: false,
            actionable: false,
            default_actionable: false,
            pending_engine: None,
            edits: [None; SETTING_COUNT],
            action: None,
            next_request: NonZeroU64::MIN,
            revision: 0,
            error: false,
        }
    }
}

impl BrowserSettingsState {
    /// Reads the most recent browser snapshot.
    #[must_use]
    pub const fn snapshot(&self) -> Option<&BrowserSettingsSnapshot> {
        self.value.as_ref()
    }

    /// Whether the browser supplies this control.
    #[must_use]
    pub fn supports_control(&self, control: SettingsControl) -> bool {
        self.value
            .as_ref()
            .is_some_and(|snapshot| snapshot.controls.has(control))
    }

    /// Whether the browser supports this action and the shell may request it.
    #[must_use]
    pub fn supports_action(&self, action: SettingsAction) -> bool {
        let actionable = if action == SettingsAction::MakeDefault {
            self.default_actionable
        } else {
            self.actionable
        };
        actionable
            && self
                .value
                .as_ref()
                .is_some_and(|snapshot| snapshot.actions.has(action))
    }

    /// Whether this control is managed by browser policy.
    #[must_use]
    pub fn managed(&self, control: SettingsControl) -> bool {
        self.value
            .as_ref()
            .is_some_and(|snapshot| snapshot.managed.has(control))
    }

    /// Whether the browser owes a result for this setting.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "BrowserSetting discriminants are the indices of the fixed settings table"
    )]
    pub fn pending(&self, setting: BrowserSetting) -> bool {
        self.edits[setting as usize].is_some()
    }

    /// Allocates a nonzero request number, shared by setting and action intents.
    pub fn next_request(&mut self) -> NonZeroU64 {
        let next = self.next_request;
        self.next_request = next.checked_add(1).unwrap_or(NonZeroU64::MIN);
        next
    }

    /// Attaches an operation to the setting represented by its typed value.
    #[expect(
        clippy::indexing_slicing,
        reason = "BrowserSetting discriminants are the indices of the fixed settings table"
    )]
    pub fn set_pending(&mut self, operation: SettingsOperation<BrowserSettingValue>) {
        self.edits[setting_for(operation.value) as usize] = Some(operation);
    }

    /// Applies newer browser snapshots and cancels operations that lost support.
    pub fn apply(&mut self, mut snapshot: BrowserSettingsSnapshot) -> Result {
        snapshot.controls = Flags::from_bits(snapshot.controls.bits() & CONTROL_MASK);
        snapshot.managed = Flags::from_bits(snapshot.managed.bits() & CONTROL_MASK);
        snapshot.actions = Flags::from_bits(snapshot.actions.bits() & ACTION_MASK);
        if snapshot.managed.bits() & !snapshot.controls.bits() != 0 {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid settings snapshot",
            ));
        }
        if self
            .value
            .as_ref()
            .is_some_and(|value| snapshot.revision <= value.revision)
        {
            return Ok(());
        }

        let controls = snapshot.controls;
        let managed = snapshot.managed;
        let editable = |control| controls.has(control) && !managed.has(control);
        self.value = Some(snapshot);
        self.revision = self.revision.wrapping_add(1);
        for slot in &mut self.edits {
            if slot.is_some_and(|edit| !editable(setting_for(edit.value).control())) {
                *slot = None;
            }
        }
        if self
            .action
            .is_some_and(|action| !self.supports_action(action.value))
        {
            self.action = None;
        }
        if !editable(SettingsControl::Search) {
            self.pending_engine = None;
        }
        Ok(())
    }

    /// Completes a request only if it is still outstanding.
    pub fn complete(&mut self, request: NonZeroU64, success: bool) {
        if let Some(slot) = self
            .edits
            .iter_mut()
            .rfind(|slot| slot.is_some_and(|edit| edit.request == request))
        {
            let Some(edit) = slot.take() else { return };
            self.error = !success
                || self
                    .value
                    .as_ref()
                    .is_none_or(|value| value.value_of(setting_for(edit.value)) != edit.value);
        } else if self.action.is_some_and(|action| action.request == request) {
            self.action = None;
            self.error = !success;
        } else {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
    }
}

fn setting_for(value: BrowserSettingValue) -> BrowserSetting {
    match value {
        BrowserSettingValue::Startup(_) => BrowserSetting::Startup,
        BrowserSettingValue::AskDownloadLocation(_) => BrowserSetting::AskDownloadLocation,
        BrowserSettingValue::ReleaseNotes(_) => BrowserSetting::ReleaseNotes,
        BrowserSettingValue::ArchiveInactiveTabs(_) => BrowserSetting::ArchiveInactiveTabs,
        BrowserSettingValue::InboxPreviews(_) => BrowserSetting::InboxPreviews,
        BrowserSettingValue::LegacyInterface(_) => BrowserSetting::LegacyInterface,
        BrowserSettingValue::KryptonServices(_) => BrowserSetting::KryptonServices,
        BrowserSettingValue::Bangs(_) => BrowserSetting::Bangs,
        BrowserSettingValue::NewTabStart(_) => BrowserSetting::NewTabStart,
    }
}

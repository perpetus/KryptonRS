//! Settings and recovery actions.

use super::{CommandSpec, HookPolicy::Sealed, spec};
use crate::model::settings::SettingsSection;

/// Settings actions never enter plugin rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    Open(SettingsSection),
    Edit,
    EnterSafeMode,
}

impl SettingsAction {
    pub(super) const fn spec(self) -> CommandSpec {
        let name = match self {
            Self::Open(_) => "settings.open",
            Self::Edit => "settings.edit",
            Self::EnterSafeMode => "plugins.safe_mode",
        };
        spec(name, Sealed)
    }
}

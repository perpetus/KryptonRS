//! What the permission levels are called, and what each of them means, for
//! chats and for programs outside of the browser.

use gpui::SharedString;
use kr_core::model::{agent_permissions::PermissionLevel, agent_programs::ProgramAccess};

pub(crate) fn level_name(level: PermissionLevel) -> SharedString {
    match level {
        PermissionLevel::ReadOnly => kr_i18n::t!("assistant-level-read-only"),
        PermissionLevel::AskFirst => kr_i18n::t!("assistant-level-ask-first"),
        PermissionLevel::Auto => kr_i18n::t!("assistant-level-auto"),
        PermissionLevel::FullAccess => kr_i18n::t!("assistant-level-full-access"),
    }
}

pub(crate) fn access_name(access: ProgramAccess) -> SharedString {
    match access {
        ProgramAccess::Reads => kr_i18n::t!("assistant-access-reads"),
        ProgramAccess::Asks => kr_i18n::t!("assistant-access-asks"),
        ProgramAccess::Acts => kr_i18n::t!("assistant-access-acts"),
    }
}

pub(crate) fn access_help(access: ProgramAccess) -> SharedString {
    match access {
        ProgramAccess::Reads => kr_i18n::t!("assistant-access-reads-help"),
        ProgramAccess::Asks => kr_i18n::t!("assistant-access-asks-help"),
        ProgramAccess::Acts => kr_i18n::t!("assistant-access-acts-help"),
    }
}

pub(crate) fn level_help(level: PermissionLevel) -> SharedString {
    match level {
        PermissionLevel::ReadOnly => kr_i18n::t!("assistant-level-read-only-help"),
        PermissionLevel::AskFirst => kr_i18n::t!("assistant-level-ask-first-help"),
        PermissionLevel::Auto => kr_i18n::t!("assistant-level-auto-help"),
        PermissionLevel::FullAccess => kr_i18n::t!("assistant-level-full-access-help"),
    }
}

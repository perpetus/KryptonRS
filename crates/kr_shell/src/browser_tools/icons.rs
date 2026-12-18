//! Shared icon role mapping for permission prompts, Task Manager, and Site
//! Permissions (`browser_tools_icons.hpp:7-38`).

use kr_core::model::browser_tools::{PermissionKind, TaskCategory};
use kr_ui::IconRole;

/// Maps a site permission capability kind to its chrome icon role.
#[must_use]
pub(crate) const fn permission_icon_role(kind: PermissionKind) -> IconRole {
    match kind {
        PermissionKind::Location => IconRole::Location,
        PermissionKind::Camera => IconRole::Camera,
        PermissionKind::Microphone => IconRole::Microphone,
        PermissionKind::Notifications => IconRole::Notifications,
        PermissionKind::Clipboard => IconRole::ClipboardPaste,
        PermissionKind::Sound => IconRole::Speaker,
        PermissionKind::Usb => IconRole::Usb,
        PermissionKind::Bluetooth => IconRole::Bluetooth,
        PermissionKind::Other
        | PermissionKind::Popups
        | PermissionKind::AutomaticDownloads
        | PermissionKind::Serial => IconRole::Settings,
    }
}

/// Maps a browser task category to its fallback icon role when no favicon is
/// present.
#[must_use]
pub(crate) const fn task_icon_role(category: TaskCategory) -> IconRole {
    match category {
        TaskCategory::Extension => IconRole::PlugPuzzle,
        TaskCategory::Browser => IconRole::WindowTop,
        TaskCategory::Tab => IconRole::Tab,
    }
}

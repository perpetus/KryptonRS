use crate::core::{
    flags::{Flag, Flags},
    geometry::Rect,
    ids::{ImageId, PermissionId, TaskId},
};

/// Category of a browser task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum TaskCategory {
    #[default]
    Tab,
    Extension,
    Browser,
}

/// Which task categories the task manager shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum TaskFilter {
    #[default]
    TabsAndExtensions,
    Browser,
    All,
}

/// Column the task manager sorts by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum TaskColumn {
    #[default]
    Name,
    Memory,
    Cpu,
    Network,
    Process,
}

/// Resource usage and available actions reported for a browser task.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTask {
    pub id: TaskId,
    pub process_id: u32,
    pub category: TaskCategory,
    pub title: String,
    pub profile: String,
    pub icon: Option<ImageId>,
    pub memory_bytes: u64,
    pub network_bytes_per_second: u64,
    /// The browser may omit a CPU sample.
    pub cpu_percent: Option<f64>,
    pub can_end: bool,
}

/// Kind of capability covered by a site permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PermissionKind {
    #[default]
    Other,
    Location,
    Camera,
    Microphone,
    Notifications,
    Clipboard,
    Popups,
    Sound,
    AutomaticDownloads,
    Usb,
    Bluetooth,
    Serial,
}

/// A persisted permission setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PermissionSetting {
    #[default]
    Default,
    Allow,
    Block,
    Ask,
    Session,
}

impl Flag for PermissionSetting {
    fn bits(self) -> u32 {
        1 << self as u32
    }
}

/// The response to an open browser permission prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Block,
    Dismiss,
}

/// One site's current permission and the settings eligible for editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePermission {
    pub id: PermissionId,
    pub origin: String,
    pub label: String,
    pub description: String,
    pub kind: PermissionKind,
    pub setting: PermissionSetting,
    pub allowed_settings: Flags<PermissionSetting>,
    pub managed: bool,
}

/// A requested capability shown in a browser permission prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionRequest {
    pub kind: PermissionKind,
    pub label: String,
}

/// Browser-supplied prompt content and preferred window anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct PermissionPrompt {
    pub id: u64,
    pub origin: String,
    pub embedding_origin: String,
    pub message: String,
    pub requests: Vec<PermissionRequest>,
    pub anchor: Rect,
    pub allow_once: bool,
    pub allow_always: bool,
}

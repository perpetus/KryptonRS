use crate::model::browser_tools::{PermissionSetting, TaskColumn, TaskFilter};

/// Labels and formatting messages for Browser Tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserToolsText {
    TaskColumn(TaskColumn),
    TaskFilter(TaskFilter),
    PermissionSetting(PermissionSetting),
    TaskManager,
    SitePermissions,
    CloseSiteInfo,
    SearchTasks,
    SearchPermissions,
    EndProcess,
    ResetPermissions,
    PermissionPromptTitle,
    AllowOnce,
    AllowAlways,
    Block,
    TaskCategory,
    BrowserTasks,
    NoTasks,
    NoPermissions,
    ClosePermissionPrompt,
    EmbeddedOrigin,
    TaskStatus,
    TaskStatusWithProfile,
    PermissionStatus,
    Byte,
    Kibibyte,
    Mebibyte,
    Size,
    Rate,
    CpuPercent,
    CpuUnavailable,
}

impl BrowserToolsText {
    /// Stable Fluent message identifier for the view to resolve.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::TaskColumn(TaskColumn::Name) => "browser-tools-column-name",
            Self::TaskColumn(TaskColumn::Memory) => "browser-tools-column-memory",
            Self::TaskColumn(TaskColumn::Cpu) => "browser-tools-column-cpu",
            Self::TaskColumn(TaskColumn::Network) => "browser-tools-column-network",
            Self::TaskColumn(TaskColumn::Process) => "browser-tools-column-process",
            Self::TaskFilter(TaskFilter::TabsAndExtensions) => {
                "browser-tools-filter-tabs-and-extensions"
            }
            Self::TaskFilter(TaskFilter::Browser) => "browser-tools-filter-browser",
            Self::TaskFilter(TaskFilter::All) => "browser-tools-filter-all",
            Self::PermissionSetting(PermissionSetting::Default) => "browser-tools-use-default",
            Self::PermissionSetting(PermissionSetting::Allow) => "browser-tools-allow",
            Self::PermissionSetting(PermissionSetting::Block) => "browser-tools-block",
            Self::PermissionSetting(PermissionSetting::Ask) => "browser-tools-ask",
            Self::PermissionSetting(PermissionSetting::Session) => {
                "browser-tools-allow-for-session"
            }
            Self::TaskManager => "browser-tools-task-manager",
            Self::SitePermissions => "browser-tools-site-permissions",
            Self::CloseSiteInfo => "browser-tools-close-site-information",
            Self::SearchTasks => "browser-tools-search-tasks",
            Self::SearchPermissions => "browser-tools-search-permissions",
            Self::EndProcess => "browser-tools-end-process",
            Self::ResetPermissions => "browser-tools-reset-permissions",
            Self::PermissionPromptTitle => "browser-tools-permission-prompt-title",
            Self::AllowOnce => "browser-tools-allow-once",
            Self::AllowAlways => "browser-tools-allow-always",
            Self::Block => "browser-tools-block-request",
            Self::TaskCategory => "browser-tools-task-category",
            Self::BrowserTasks => "browser-tools-browser-tasks",
            Self::NoTasks => "browser-tools-no-matching-tasks",
            Self::NoPermissions => "browser-tools-no-matching-permissions",
            Self::ClosePermissionPrompt => "browser-tools-close-permission-request",
            Self::EmbeddedOrigin => "browser-tools-embedded-origin",
            Self::TaskStatus => "browser-tools-task-status",
            Self::TaskStatusWithProfile => "browser-tools-task-status-with-profile",
            Self::PermissionStatus => "browser-tools-permission-status",
            Self::Byte => "browser-tools-byte",
            Self::Kibibyte => "browser-tools-kibibyte",
            Self::Mebibyte => "browser-tools-mebibyte",
            Self::Size => "browser-tools-size",
            Self::Rate => "browser-tools-rate",
            Self::CpuPercent => "browser-tools-cpu-percent",
            Self::CpuUnavailable => "browser-tools-cpu-unavailable",
        }
    }
}

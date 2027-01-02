use crate::model::layout::PageMargins;

/// Navigation section of the Settings panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[repr(u32)]
pub enum SettingsSection {
    General = 0,
    #[default]
    Appearance = 1,
    Privacy = 2,
    Search = 3,
    Downloads = 4,
    Languages = 5,
    Accessibility = 6,
    About = 7,
    Workspaces = 8,
    KeyboardShortcuts = 10,
    Links = 11,
    BrowserIcon = 12,
    Containers = 13,
    Sync = 14,
    Assistant = 15,
    Plugins = 16,
}

impl SettingsSection {
    /// Whether the page has switches of the browser's optional features.
    #[must_use]
    pub const fn lists_optional_features(self) -> bool {
        matches!(self, Self::Privacy | Self::Assistant)
    }
}

/// Layout presets shared by appearance and onboarding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum LayoutChoice {
    Classic = 0,
    Compact = 1,
    Dynamic = 2,
    Sidebar = 3,
    SidebarAndToolbar = 4,
    Collapsed = 5,
}

/// Browser-provided keyboard shortcut and editable binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutCommand {
    pub id: u32,
    pub group: String,
    pub label: String,
    pub defaults: Vec<String>,
    pub binding: String,
}

/// Browser key metadata, interpreted when keyboard routing is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutChord {
    pub key: u32,
    pub modifiers: u32,
}

/// Response to a shortcut binding edit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShortcutResult {
    Ok,
    Conflict(u32),
    #[default]
    Rejected,
}

/// A toggle or margin selection made in layout settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutEdit {
    SeamlessToolbar(bool),
    SidebarRight(bool),
    CenteredAddress(bool),
    MinimalAddress(bool),
    RoundedFrame(bool),
    PageMargins(PageMargins),
    NarrowSidebarRail(bool),
    CompactMode(bool),
    PinTop(bool),
    PinSidebar(bool),
    WorkspaceSwipe(bool),
    NewTabsAtTop(bool),
    MiddleClickSleep(bool),
    QuickWindowForExternalLinks(bool),
    QuickWindowGlobalShortcut(bool),
    GlanceShiftClick(bool),
    GlanceCrossSite(bool),
}

use crate::core::flags::{Flag, Flags};

/// Browser-owned layout choices. A user can change orientation independently
/// of the stored vertical layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LayoutFlag {
    SidebarRight = 1 << 0,
    SidebarCollapsed = 1 << 1,
    SidebarAutohide = 1 << 2,
    ToolbarSingle = 1 << 3,
    ToolbarCollapsed = 1 << 4,
    SidebarIconOnly = 1 << 5,
    CompactMode = 1 << 6,
    CompactHideSidebar = 1 << 7,
    CompactHideToolbar = 1 << 8,
    TabsClassic = 1 << 9,
    TabsCompact = 1 << 10,
    TabsDynamic = 1 << 11,
    CenteredAddress = 1 << 12,
    MinimalAddress = 1 << 13,
    SquareFrame = 1 << 14,
    CompactTargetsExplicit = 1 << 15,
    WorkspaceSwipe = 1 << 16,
    MiddleClickSleep = 1 << 17,
    ExternalLinksInMain = 1 << 18,
    GlanceShiftClickOff = 1 << 19,
    GlanceCrossSiteOff = 1 << 20,
    QuickWindowGlobalShortcutOff = 1 << 21,
    NarrowSidebarRail = 1 << 22,
    CompactPageBorders = 1 << 23,
    FramelessMode = 1 << 24,
    MinimalMargins = 1 << 25,
    SeamlessToolbar = 1 << 26,
    /// Unset opens new tabs at the top of a vertical list.
    NewTabsAtEnd = 1 << 27,
}

impl Flag for LayoutFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Saved window layout settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutPrefs {
    pub flags: Flags<LayoutFlag>,
    /// An unset width uses the design token default.
    pub sidebar_width: Option<f32>,
}

impl Default for LayoutPrefs {
    fn default() -> Self {
        Self {
            flags: LayoutFlag::MinimalMargins.into(),
            sidebar_width: None,
        }
    }
}

/// Spacing between the page and the window edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMargins {
    Standard,
    Compact,
    Minimal,
}

/// The layout used for the tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TabLayout {
    Classic = 0,
    Compact = 1,
    Vertical = 2,
    Dynamic = 3,
}

/// The three persistent vertical window arrangements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarLayout {
    Multiple,
    Single,
    Collapsed,
}

/// Compact mode can independently hide either bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactMode {
    Off,
    HideSidebar,
    HideToolbar,
    HideBoth,
}

/// The sidebar may be full width, an icon rail, or revealed at the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarMode {
    Expanded,
    Collapsed,
    Floating,
}

/// Which sidebar control was activated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarToggle {
    Cycle,
    Collapse,
    Compact,
}

/// Resolves competing tab-layout flags in browser priority order.
#[must_use]
pub fn tab_layout_of(flags: Flags<LayoutFlag>) -> TabLayout {
    if flags.has(LayoutFlag::TabsDynamic) {
        TabLayout::Dynamic
    } else if flags.has(LayoutFlag::TabsCompact) {
        TabLayout::Compact
    } else if flags.has(LayoutFlag::TabsClassic) {
        TabLayout::Classic
    } else {
        TabLayout::Vertical
    }
}

/// Collapsed surfaces take precedence over the single-toolbar flag.
#[must_use]
pub fn browser_layout_of(flags: Flags<LayoutFlag>) -> ToolbarLayout {
    if flags.has(LayoutFlag::ToolbarCollapsed) || flags.has(LayoutFlag::SidebarIconOnly) {
        ToolbarLayout::Collapsed
    } else if flags.has(LayoutFlag::ToolbarSingle) {
        ToolbarLayout::Single
    } else {
        ToolbarLayout::Multiple
    }
}

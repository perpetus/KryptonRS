/// Messages for layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutText {
    CompactMode,
    HorizontalTabs,
    VerticalTabs,
    LayoutClassic,
    LayoutCompact,
    LayoutDynamic,
    LayoutSidebar,
    LayoutSidebarToolbar,
    LayoutCollapsed,
    SettingsSeamlessToolbar,
    SettingsSeamlessToolbarDetail,
    SettingsSeamlessToolbarUnavailable,
}

impl LayoutText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::CompactMode => "layout-compact-mode",
            Self::HorizontalTabs => "layout-horizontal-tabs",
            Self::VerticalTabs => "layout-vertical-tabs",
            Self::LayoutClassic => "layout-classic",
            Self::LayoutCompact => "layout-compact",
            Self::LayoutDynamic => "layout-dynamic",
            Self::LayoutSidebar => "layout-sidebar",
            Self::LayoutSidebarToolbar => "layout-sidebar-toolbar",
            Self::LayoutCollapsed => "layout-collapsed",
            Self::SettingsSeamlessToolbar => "layout-seamless-toolbar",
            Self::SettingsSeamlessToolbarDetail => "layout-seamless-toolbar-detail",
            Self::SettingsSeamlessToolbarUnavailable => "layout-seamless-toolbar-unavailable",
        }
    }
}

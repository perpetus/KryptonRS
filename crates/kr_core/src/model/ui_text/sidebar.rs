/// Messages for sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarText {
    ToggleSidebar,
    NewTab,
    ExpandSidebar,
    Create,
    ResizeSidebar,
    ResizeHint,
    CloseTab,
    Tabs,
}

impl SidebarText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::ToggleSidebar => "sidebar-toggle-sidebar",
            Self::NewTab => "sidebar-new-tab",
            Self::ExpandSidebar => "sidebar-expand-sidebar",
            Self::Create => "sidebar-create",
            Self::ResizeSidebar => "sidebar-resize-sidebar",
            Self::ResizeHint => "sidebar-resize-hint",
            Self::CloseTab => "sidebar-close-tab",
            Self::Tabs => "sidebar-tabs",
        }
    }
}

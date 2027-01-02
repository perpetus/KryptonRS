//! The bounded slot catalogue.

/// The way a contribution combines with its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotMode {
    Before,
    After,
    Wrap,
    Replace,
}

impl SlotMode {
    pub const NAMES: [(&str, Self); 4] = [
        ("before", Self::Before),
        ("after", Self::After),
        ("wrap", Self::Wrap),
        ("replace", Self::Replace),
    ];
}

/// The order matches the per-window slot registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum SlotId {
    SidebarHeader,
    SidebarFooter,
    ToolbarLeading,
    ToolbarTrailing,
    StartPageBelowBar,
    CommandBarResults,
    MenuApp,
    MenuTab,
    MenuSpace,
    SettingsNav,
}

/// Capability and bounds for one mount point.
#[derive(Clone, Copy, Debug)]
pub struct SlotSpec {
    pub id: SlotId,
    pub name: &'static str,
    pub purpose: &'static str,
    pub modes: &'static [SlotMode],
    pub max_contributions: usize,
    pub max_nodes: usize,
}

const ADD: &[SlotMode] = &[SlotMode::Before, SlotMode::After];
const PANEL: &[SlotMode] = &[
    SlotMode::Before,
    SlotMode::After,
    SlotMode::Wrap,
    SlotMode::Replace,
];

const fn slot(
    id: SlotId,
    name: &'static str,
    purpose: &'static str,
    modes: &'static [SlotMode],
) -> SlotSpec {
    SlotSpec {
        id,
        name,
        purpose,
        modes,
        max_contributions: 3,
        max_nodes: 24,
    }
}

/// Sealed UI areas have no corresponding slot ID.
pub const SLOTS: [SlotSpec; 10] = [
    slot(
        SlotId::SidebarHeader,
        "sidebar.header",
        "Small panels above the tab list",
        ADD,
    ),
    slot(
        SlotId::SidebarFooter,
        "sidebar.footer",
        "Space counters and quick actions",
        ADD,
    ),
    slot(
        SlotId::ToolbarLeading,
        "toolbar.leading",
        "Leading quick actions",
        ADD,
    ),
    slot(
        SlotId::ToolbarTrailing,
        "toolbar.trailing",
        "Trailing quick actions",
        ADD,
    ),
    slot(
        SlotId::StartPageBelowBar,
        "start_page.below_bar",
        "Small panels below the resting bar",
        PANEL,
    ),
    slot(
        SlotId::CommandBarResults,
        "command_bar.results",
        "Extra rows in non-chat results",
        ADD,
    ),
    slot(SlotId::MenuApp, "menu.app", "App menu actions", ADD),
    slot(SlotId::MenuTab, "menu.tab", "Actions for the menu tab", ADD),
    slot(
        SlotId::MenuSpace,
        "menu.space",
        "Actions for the menu Space",
        ADD,
    ),
    slot(
        SlotId::SettingsNav,
        "settings.nav",
        "Extra controls below the built-in sections",
        &[SlotMode::After],
    ),
];

impl SlotId {
    /// Metadata for this mount.
    #[expect(
        clippy::indexing_slicing,
        reason = "SlotId is contiguous and indexes the catalogue below"
    )]
    pub const fn spec(self) -> &'static SlotSpec {
        &SLOTS[self as usize]
    }
}

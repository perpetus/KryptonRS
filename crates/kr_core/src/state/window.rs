use crate::core::{
    color::Color,
    flags::{Flag, Flags},
};
use crate::model::{
    actions::Action,
    layout::{LayoutFlag, LayoutPrefs, TabLayout, ToolbarLayout, browser_layout_of, tab_layout_of},
    window::{NativeTitleBarMetrics, QuickWindowInfo, Theme, WindowState},
};
use crate::state::workspace_swipe_state::WorkspaceSwipeState;

/// Browser window state and its local reveal overrides.
#[derive(Debug, Default)]
pub struct WindowChromeState {
    pub window: WindowState,
    pub theme: Theme,
    pub actions: Vec<Action>,
    prefs: LayoutPrefs,
    quick_window: Option<QuickWindowInfo>,
    pub window_transparency: bool,
    pub system_accent: Color,
    pub native_titlebar: NativeTitleBarMetrics,
    pub workspace_swipe: WorkspaceSwipeState,
    pub sidebar_revealed: bool,
    pub toolbar_revealed: bool,
    pub sidebar_visibility: Option<bool>,
    pub right_to_left: bool,
}

/// A quick-window update affects navigation and Library, and can also alter layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickWindowChange {
    pub changed: bool,
    pub layout: bool,
}

impl WindowChromeState {
    /// Saved options published by the browser.
    #[must_use]
    pub const fn prefs(&self) -> &LayoutPrefs {
        &self.prefs
    }

    /// Quick-window metadata once supplied by the browser.
    #[must_use]
    pub const fn quick_window(&self) -> Option<&QuickWindowInfo> {
        self.quick_window.as_ref()
    }

    /// Applies a quick-window update and detects address-only layout changes.
    pub fn set_quick_window(&mut self, info: QuickWindowInfo) -> QuickWindowChange {
        if self.quick_window.as_ref() == Some(&info) {
            return QuickWindowChange::default();
        }
        let layout = info.address_only
            != self
                .quick_window
                .as_ref()
                .is_some_and(|old| old.address_only);
        self.quick_window = Some(info);
        QuickWindowChange {
            changed: true,
            layout,
        }
    }

    /// Changes the preferences and returns whether hover reveals were cleared.
    pub fn set_layout_prefs(&mut self, prefs: LayoutPrefs) -> bool {
        let mut previous = self.prefs.flags;
        if previous.has(LayoutFlag::WorkspaceSwipe) != prefs.flags.has(LayoutFlag::WorkspaceSwipe) {
            self.workspace_swipe.reset();
        }
        if single_frameless(previous) && single_frameless(prefs.flags) {
            previous.set(
                LayoutFlag::CompactHideToolbar,
                prefs.flags.has(LayoutFlag::CompactHideToolbar),
            );
        }
        let sidebar_mode = Flags::from_bits(
            [
                LayoutFlag::SidebarCollapsed,
                LayoutFlag::SidebarAutohide,
                LayoutFlag::ToolbarSingle,
                LayoutFlag::ToolbarCollapsed,
                LayoutFlag::SidebarIconOnly,
                LayoutFlag::CompactMode,
                LayoutFlag::CompactHideSidebar,
                LayoutFlag::CompactHideToolbar,
                LayoutFlag::CompactTargetsExplicit,
                LayoutFlag::FramelessMode,
                LayoutFlag::TabsClassic,
                LayoutFlag::TabsCompact,
                LayoutFlag::TabsDynamic,
            ]
            .into_iter()
            .fold(0, |bits, flag| bits | flag.bits()),
        );
        if (self.prefs.flags & sidebar_mode) != (prefs.flags & sidebar_mode) {
            self.sidebar_visibility = None;
        }
        let reset = previous != prefs.flags;
        if reset {
            self.sidebar_revealed = false;
            self.toolbar_revealed = false;
        }
        self.prefs = prefs;
        reset
    }
}

fn single_frameless(flags: Flags<LayoutFlag>) -> bool {
    flags.has(LayoutFlag::CompactMode)
        && flags.has(LayoutFlag::FramelessMode)
        && tab_layout_of(flags) == TabLayout::Vertical
        && browser_layout_of(flags) == ToolbarLayout::Single
}

/// Messages for tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabsText {
    MuteTab,
    UnmuteTab,
    ClearTabs,
    ClearTabsHelp,
    TabsCleared,
    NewTabOpensSearchBar,
    NewTabOpensPage,
    NewTabsAtTop,
    NewTabsAtTopHelp,
    ResetTabIcon,
    TabSwitcher,
    TabSwitcherHint,
    TabSwitcherAwakeOnly,
    TabSwitcherAwakeHelp,
    GraySleepingTabs,
    GraySleepingTabsHelp,
    MiddleClickPinned,
    MiddleClickClose,
    MiddleClickSleep,
    RenameTab,
    RenameTabSave,
    RenameTabReset,
    RenameTabError,
    ResetPinnedTab,
}

impl TabsText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::MuteTab => "tabs-mute-tab",
            Self::UnmuteTab => "tabs-unmute-tab",
            Self::ClearTabs => "tabs-clear-tabs",
            Self::ClearTabsHelp => "tabs-clear-tabs-help",
            Self::TabsCleared => "tabs-cleared",
            Self::NewTabOpensSearchBar => "tabs-new-tab-opens-search-bar",
            Self::NewTabOpensPage => "tabs-new-tab-opens-page",
            Self::NewTabsAtTop => "tabs-new-tabs-at-top",
            Self::NewTabsAtTopHelp => "tabs-new-tabs-at-top-help",
            Self::ResetTabIcon => "tabs-reset-tab-icon",
            Self::TabSwitcher => "tabs-tab-switcher",
            Self::TabSwitcherHint => "tabs-tab-switcher-hint",
            Self::TabSwitcherAwakeOnly => "tabs-tab-switcher-awake-only",
            Self::TabSwitcherAwakeHelp => "tabs-tab-switcher-awake-help",
            Self::GraySleepingTabs => "tabs-gray-sleeping-tabs",
            Self::GraySleepingTabsHelp => "tabs-gray-sleeping-tabs-help",
            Self::MiddleClickPinned => "tabs-middle-click-pinned",
            Self::MiddleClickClose => "tabs-middle-click-close",
            Self::MiddleClickSleep => "tabs-middle-click-sleep",
            Self::RenameTab => "tabs-rename-tab",
            Self::RenameTabSave => "tabs-rename-tab-save",
            Self::RenameTabReset => "tabs-rename-tab-reset",
            Self::RenameTabError => "tabs-rename-tab-error",
            Self::ResetPinnedTab => "tabs-reset-pinned-tab",
        }
    }
}

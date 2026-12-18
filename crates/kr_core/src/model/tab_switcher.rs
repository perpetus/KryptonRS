use crate::core::ids::TabId;
use crate::model::tabs::TabPreviewData;

/// Limits controls and decoded snapshots independently of the number of tabs.
pub const TAB_SWITCHER_PAGE_SIZE: usize = 5;

/// Current selection and the browser's previews for the requested page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabSwitcherState {
    pub open: bool,
    pub tabs: Vec<TabId>,
    pub selected: usize,
    pub request: u32,
    pub previews: [TabPreviewData; TAB_SWITCHER_PAGE_SIZE],
}

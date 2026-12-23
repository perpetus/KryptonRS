use crate::core::ids::TabId;
use crate::model::boost::{BoostDraft, BoostEditorState};

impl BoostEditorState {
    /// Preserves the serial when the same browser draft is reopened.
    pub fn open(&mut self, mut value: BoostDraft) {
        let resume = self.open
            && self.draft.id == value.id
            && self.draft.tab == value.tab
            && self.draft.revision == value.revision;
        value.serial = self.draft.serial.wrapping_add(u32::from(!resume)).max(1);
        *self = Self {
            open: true,
            picking: false,
            draft: value,
        };
    }

    /// Replaces the current draft and page selection mode.
    pub fn update(&mut self, value: BoostDraft, picking: bool) {
        self.draft = value;
        self.picking = picking;
    }

    /// Closes the editor and releases its page selection mode.
    pub fn close(&mut self) {
        self.open = false;
        self.picking = false;
    }

    /// Closes an editor whose tab the browser removed.
    pub fn forget_tab(&mut self, tab: TabId) {
        if self.open && self.draft.tab == Some(tab) {
            self.close();
        }
    }
}

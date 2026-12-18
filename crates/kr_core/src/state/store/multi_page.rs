use crate::{
    core::{ids::SplitGroupId, result::Result},
    model::multi_page::split::SplitGroup,
    state::{
        multi_page_state::MultiPageChange,
        store::{Changes, Dirty, Store, change},
    },
};

impl Store {
    /// Applies a browser split revision after all its member tabs have arrived.
    pub fn upsert_split_group(&mut self, group: SplitGroup) -> Result<Changes> {
        let update = self.multi_page.upsert_split(&self.tabs, group)?;
        Ok(self.apply_split_change(update))
    }

    /// Removes a split without changing its member tabs or their order.
    pub fn remove_split_group(&mut self, id: SplitGroupId, revision: u64) -> Result<Changes> {
        let update = self.multi_page.remove_split(id, revision)?;
        Ok(self.apply_split_change(update))
    }

    fn apply_split_change(&mut self, update: MultiPageChange) -> Changes {
        if update.tabs {
            self.menus.invalidate_page_navigation();
        }
        change(Dirty::MultiPage, update.multi_page)
            | change(Dirty::Tabs, update.tabs)
            | change(Dirty::ActiveTab, update.active_tab)
    }
}

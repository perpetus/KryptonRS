use crate::{
    core::{
        geometry::Rect,
        ids::{SplitGroupId, TabId},
        result::{Error, ErrorCode, Result},
    },
    model::multi_page::{
        glance::GlanceState,
        split::{SplitGroup, SplitLayout},
    },
    state::{
        multi_page_state::MultiPageChange,
        store::{Changes, Dirty, Store, appearance_editors::AppearanceDismissalSource, change},
    },
};

impl Store {
    /// Opens the split dialog from the presented tab or its current group.
    pub fn open_split_chooser(&mut self, layout: Option<SplitLayout>) -> (Changes, Result) {
        let dismissed = self.retire_boost_draft(AppearanceDismissalSource::SplitChooser);
        if self.onboarding.open || !self.presented {
            return (dismissed, Err(split_unavailable()));
        }
        if let Err(error) = self.multi_page.open_chooser(&self.tabs) {
            return (dismissed, Err(error));
        }
        if let Some(layout) = layout {
            self.multi_page.set_chooser_layout(layout);
        }
        (dismissed | Dirty::MultiPage.into(), Ok(()))
    }

    /// Opens the arrangement popup for a particular pane and revision.
    pub fn open_split_options(&mut self, tab: TabId, anchor: Rect) -> Result<Changes> {
        if self.onboarding.open || !self.presented {
            return Err(split_unavailable());
        }
        self.multi_page.open_options(&self.tabs, tab, anchor)?;
        Ok(Dirty::MultiPage.into())
    }

    /// Validates the selected tabs against current workspace membership.
    pub fn set_split_selection(&mut self, selected: &[TabId]) -> Result<Changes> {
        self.multi_page
            .set_selection(&self.tabs, self.workspaces.active(), selected)?;
        Ok(Dirty::MultiPage.into())
    }

    /// Previews the selected arrangement before the host creates a split.
    #[must_use]
    pub fn select_split_layout(&mut self, layout: SplitLayout) -> Changes {
        change(Dirty::MultiPage, self.multi_page.set_chooser_layout(layout))
    }

    /// Clears the chooser and invalidates its deferred actions.
    #[must_use]
    pub fn dismiss_split_chooser(&mut self) -> Changes {
        change(Dirty::MultiPage, self.multi_page.close_chooser())
    }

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

    /// Applies the browser's current Glance phase and prompt geometry.
    pub fn set_glance(&mut self, state: GlanceState) -> Result<Changes> {
        let update = self.multi_page.set_glance(&self.tabs, state)?;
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

fn split_unavailable() -> Error {
    Error::new(ErrorCode::Unsupported, "Split chooser is unavailable")
}

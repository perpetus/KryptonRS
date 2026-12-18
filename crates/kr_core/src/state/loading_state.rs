use crate::core::{
    ids::TabId,
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    loading_progress::{LoadProgressUpdate, LoadingProgressState, is_progress_page},
    navigation::NavState,
};
use crate::state::{loading_progress::LoadingProgress, tabs::TabsState};

/// Active navigation and its progress, advanced by browser events.
#[derive(Debug, Default)]
pub struct NavigationState {
    nav: NavState,
    loading: LoadingProgress,
    address_focused: bool,
}

impl NavigationState {
    /// Current browser navigation data.
    #[must_use]
    pub const fn nav(&self) -> &NavState {
        &self.nav
    }

    /// Latest progress for the active page.
    #[must_use]
    pub const fn progress(&self) -> &LoadingProgressState {
        self.loading.state()
    }

    /// Whether the address field currently has input focus.
    #[must_use]
    pub const fn address_focused(&self) -> bool {
        self.address_focused
    }

    /// Synchronizes browser navigation even before a detailed progress update.
    pub fn set_nav(&mut self, active: Option<TabId>, nav: NavState) {
        self.loading.sync_navigation(
            active,
            nav.is_loading,
            !self.nav.is_loading || self.nav.full_url != nav.full_url,
            is_progress_page(&nav.full_url),
        );
        self.nav = nav;
    }

    /// Clears progress when the browser changes or clears the active tab.
    pub fn reset_active(&mut self, active: Option<TabId>) {
        self.loading.reset(active);
    }

    /// Applies a browser activation and resets load progress for the new page.
    pub fn set_active_tab(&mut self, tabs: &mut TabsState, active: Option<TabId>) -> Result<bool> {
        let changed = tabs.set_active(active)?;
        if changed {
            self.reset_active(active);
        }
        Ok(changed)
    }

    /// Validates a browser progress update, and reports whether it changed the current display.
    pub fn set_load_progress(
        &mut self,
        active: Option<TabId>,
        update: LoadProgressUpdate,
    ) -> Result<bool> {
        if update.tab.is_none()
            || update.navigation_id == 0
            || !(0.0..=1.0).contains(&update.progress)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "invalid load progress",
            ));
        }
        Ok(active == update.tab
            && self
                .loading
                .update(update, is_progress_page(&self.nav.full_url)))
    }

    /// Updates address focus and reports whether progress or the command bar needs refreshing.
    pub fn set_address_focused(&mut self, focused: bool) -> bool {
        let changed = self.address_focused != focused;
        self.address_focused = focused;
        changed
    }
}

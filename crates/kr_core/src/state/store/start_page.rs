//! Krypton's own new tab page.

use crate::{
    model::{appearance::AppearanceFlag, tabs::TabFlag},
    state::store::Store,
};

impl Store {
    /// Whether the page area shows the new tab page. In a split the browser
    /// draws every page itself.
    #[must_use]
    pub fn on_start_page(&self) -> bool {
        self.on_new_tab() && self.agent.chat_tab != self.tabs.active()
    }

    /// Whether the interface draws the new tab page. The user can have the
    /// browser's own instead.
    #[must_use]
    pub fn draws_start_page(&self) -> bool {
        self.on_start_page()
            && !self
                .settings
                .appearance()
                .flags
                .has(AppearanceFlag::StandardNewTabPage)
    }

    /// Whether the page area shows a chat in place of the new tab page.
    pub(super) fn on_chat_tab(&self) -> bool {
        self.agent.chat_tab.is_some()
            && self.agent.chat_tab == self.tabs.active()
            && self.on_new_tab()
    }

    fn on_new_tab(&self) -> bool {
        !self.is_quick_address_only()
            && self.tabs.active().is_some_and(|id| {
                self.multi_page.presented_tab(Some(id)) == Some(id)
                    && self.multi_page.split_for_tab(id).is_none()
                    && self
                        .tabs
                        .find(id)
                        .is_some_and(|tab| tab.flags.has(TabFlag::StartPage))
            })
    }
}

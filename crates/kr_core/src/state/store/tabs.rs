use std::collections::HashSet;

use crate::{
    core::{
        color::Color,
        ids::TabId,
        result::{Error, ErrorCode, Result},
    },
    model::tabs::{Tab, TabFlag, TabPreviewData},
    state::{
        store::{AddressEffects, Changes, Dirty, Store, change},
        tab_previews::SwitcherPreview,
        tabs::{TabRemovalContext, TabUpdate},
    },
};

const RECENT_TAB_LIMIT: usize = 64;

impl Store {
    /// Inserts a tab at its browser index, then closes Library unless the tab
    /// answers a background open from History.
    pub fn insert_tab(&mut self, index: usize, tab: Tab) -> Result<Changes> {
        self.tabs.insert(index, tab, &self.folders)?;
        if let Some(remaining) = self.library.background_opens.checked_sub(1) {
            self.library.background_opens = remaining;
            return Ok(Dirty::Tabs.into());
        }
        Ok(self.close_library() | Dirty::Tabs.into())
    }

    /// Updates one tab, preserving independently published page colour.
    pub fn update_tab(&mut self, tab: Tab) -> Result<Changes> {
        let id = tab.id;
        let (space_changed, sleeping_changed) = self.tabs.find(id).map_or((false, false), |old| {
            (
                old.space != tab.space,
                old.flags.has(TabFlag::Sleeping) != tab.flags.has(TabFlag::Sleeping),
            )
        });
        let shown = match self.tabs.update(tab, &self.folders)? {
            TabUpdate::Same => return Ok(Changes::EMPTY),
            TabUpdate::Details => {
                self.detailed_tabs.push(id);
                Dirty::TabDetails
            }
            TabUpdate::Place => Dirty::Tabs,
        };
        if space_changed {
            self.containers.invalidate_tab(id);
        }
        Ok(Changes::from(shown)
            | change(Dirty::Containers, space_changed)
            | if space_changed || sleeping_changed {
                self.dismiss_switcher()
            } else {
                Changes::EMPTY
            })
    }

    /// Moves one tab to the final browser index.
    pub fn move_tab(&mut self, id: TabId, index: usize) -> Result<Changes> {
        Ok(change(Dirty::Tabs, self.tabs.move_tab(id, index)?))
    }

    /// Settles dependent state while the removed tab can still be resolved.
    pub fn remove_tab(&mut self, id: TabId) -> Result<Changes> {
        let removed = TabRemovalContext {
            tabs: &mut self.tabs,
            navigation: &mut self.navigation,
            multi_page: &mut self.multi_page,
            preview: &mut self.tab_preview,
            workspace_editor: &mut self.workspace_editor,
            boost_editor: &mut self.boost,
        }
        .remove(id)?;
        self.recent_tabs.retain(|tab| *tab != id);
        self.containers.forget_tab(id);
        self.inbox.forget_tab(id);
        Ok(Changes::from(Dirty::Tabs)
            | self.dismiss_switcher()
            | change(
                Dirty::ActiveTab,
                removed.removed.was_active || removed.multi_page.active_tab,
            )
            | change(Dirty::Loading, removed.removed.was_active)
            | change(Dirty::MultiPage, removed.multi_page.multi_page)
            | change(Dirty::TabPreview, removed.tab_preview)
            | change(
                Dirty::WorkspaceEditor,
                removed.workspace_editor || removed.boost_editor,
            )
            | change(Dirty::Layout, removed.layout))
    }

    /// Makes the list match the browser's whole list, for when a single change did not fit.
    ///
    /// A tab that both lists have keeps its page colour and the state that depends on it.
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`], and changes nothing, when a tab appears twice
    /// or `active` is not in the list.
    pub fn replace_tabs(
        &mut self,
        tabs: Vec<Tab>,
        active: Option<TabId>,
    ) -> Result<AddressEffects> {
        let listed: HashSet<TabId> = tabs.iter().map(|tab| tab.id).collect();
        if listed.len() != tabs.len() || active.is_some_and(|id| !listed.contains(&id)) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "The tab list has a duplicate or lacks the active tab",
            ));
        }
        let closed: Vec<TabId> = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| tab.id)
            .filter(|id| !listed.contains(id))
            .collect();
        let mut changes = Changes::EMPTY;
        for id in closed {
            changes |= self.remove_tab(id)?;
        }
        for (index, tab) in tabs.into_iter().enumerate() {
            let id = tab.id;
            if self.tabs.find(id).is_some() {
                changes |= self.update_tab(tab)?;
                changes |= self.move_tab(id, index)?;
            } else {
                self.tabs.insert(index, tab, &self.folders)?;
                changes |= Dirty::Tabs.into();
            }
        }
        let mut effects = self.set_active_tab(active)?;
        effects.changes |= changes;
        Ok(effects)
    }

    /// Sets or clears browser selection, closes any open command bar, and returns
    /// both view dirtiness and outbound address-state effects (`shell.cpp:282-304`).
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`](crate::core::result::ErrorCode::InvalidArgument)
    /// when `id` is not a known tab.
    pub fn set_active_tab(&mut self, id: Option<TabId>) -> Result<AddressEffects> {
        let cancel_request = self
            .command_bar
            .open
            .then(|| self.command_bar.browser_request_id())
            .flatten();
        let was_open = self.command_bar.open;
        let selection_changed = self.navigation.set_active_tab(&mut self.tabs, id)?;
        let mut changes = self.dismiss_switcher();
        if let Some(id) = id
            && self.recent_tabs.front() != Some(&id)
        {
            self.recent_tabs.retain(|tab| *tab != id);
            self.recent_tabs.push_front(id);
            self.recent_tabs.truncate(RECENT_TAB_LIMIT);
        }
        let mut effects = AddressEffects::default();
        if selection_changed {
            self.address_tab_generation = self.address_tab_generation.wrapping_add(1);
            self.menus.invalidate_page_navigation();
            changes |= self.close_address() | Dirty::ActiveTab.into() | Dirty::Loading.into();
            if was_open {
                effects.cancel_suggestions = cancel_request;
                effects.notify_address_state = true;
                effects.stop_dictation = true;
            }
        }
        effects.changes = changes;
        Ok(effects)
    }

    /// Updates an opaque sampled page colour. Only the active colour affects chrome.
    pub fn set_tab_page_color(&mut self, id: TabId, color: Color) -> Result<Changes> {
        Ok(change(
            Dirty::PageColor,
            self.tabs.set_page_color(id, color)?,
        ))
    }

    /// Accepts a preview reply for the current switcher page or hover request.
    #[must_use]
    pub fn set_tab_preview(&mut self, request: u32, id: TabId, data: TabPreviewData) -> Changes {
        if self.tab_switcher.expects_preview(request, id) {
            return change(
                Dirty::TabSwitcher,
                self.tab_switcher.set_preview(request, id, data) == SwitcherPreview::Changed,
            );
        }
        change(Dirty::TabPreview, self.tab_preview.set(request, id, data))
    }

    /// Begins a passive tab hover preview request for `tab`.
    #[must_use]
    pub fn begin_tab_preview(&mut self, tab: TabId, request: u32) -> Changes {
        self.tab_preview.begin(tab, request);
        Dirty::TabPreview.into()
    }

    /// Ends the active tab preview request when its id matches.
    #[must_use]
    pub fn end_tab_preview(&mut self, request: u32) -> Changes {
        if self.tab_preview.request != request {
            return Changes::EMPTY;
        }
        change(Dirty::TabPreview, self.tab_preview.end())
    }

    /// Opens the Ctrl+Tab switcher with browser-eligible candidate ordering
    /// (`tab_switcher_controller.cpp:84-122`).
    ///
    /// Returns `(changes, page_tabs, handled)`.
    #[must_use]
    pub fn open_tab_switcher(
        &mut self,
        delta: i32,
        next_request: u32,
    ) -> (Changes, Option<Vec<TabId>>, bool) {
        use crate::model::appearance::AppearanceFlag;
        let awake_only = self
            .settings
            .appearance()
            .flags
            .has(AppearanceFlag::SwitcherAwakeOnly);
        let active_space = self.workspaces.active();
        let is_eligible = |tab: &Tab| {
            (!awake_only || !tab.flags.has(TabFlag::Sleeping))
                && (tab.flags.has(TabFlag::Favorite)
                    || active_space.is_none()
                    || tab.space == active_space)
        };
        let mut candidates = Vec::with_capacity(self.tabs.tabs().len());
        for &id in &self.recent_tabs {
            if let Some(tab) = self.tabs.find(id)
                && is_eligible(tab)
            {
                candidates.push(id);
            }
        }
        for tab in self.tabs.tabs() {
            if is_eligible(tab) && !self.recent_tabs.contains(&tab.id) {
                candidates.push(tab.id);
            }
        }
        if candidates.len() < 2 {
            // Match `tab_switcher_controller.cpp:104-105`: still consumed.
            return (Changes::EMPTY, None, true);
        }
        // Start at 0 and step by `delta` (`tab_switcher_controller.cpp:108-109`).
        self.tab_switcher.open(candidates, 0);
        self.tab_switcher.move_selection(delta);
        self.tab_switcher.begin_page(next_request);
        let page = self.tab_switcher_page_tabs();
        let changes =
            Changes::from(Dirty::TabSwitcher) | self.dismiss_preview() | self.close_library();
        (changes, Some(page), true)
    }

    /// Moves selection within an already-open tab switcher.
    ///
    /// Returns `(changes, cancelled_request, next_page_tabs)` when the visible
    /// 5-card page changed.
    #[must_use]
    pub fn move_tab_switcher(
        &mut self,
        delta: i32,
        next_request: u32,
    ) -> (Changes, Option<u32>, Option<Vec<TabId>>) {
        use crate::model::tab_switcher::TAB_SWITCHER_PAGE_SIZE;
        if !self.tab_switcher.open {
            return (Changes::EMPTY, None, None);
        }
        let old_page = self.tab_switcher.selected / TAB_SWITCHER_PAGE_SIZE;
        let old_request = self.tab_switcher.request;
        self.tab_switcher.move_selection(delta);
        let new_page = self.tab_switcher.selected / TAB_SWITCHER_PAGE_SIZE;
        if new_page != old_page {
            self.tab_switcher.begin_page(next_request);
            return (
                Dirty::TabSwitcher.into(),
                (old_request != 0).then_some(old_request),
                Some(self.tab_switcher_page_tabs()),
            );
        }
        (Dirty::TabSwitcher.into(), None, None)
    }

    /// Closes the Ctrl+Tab switcher and returns any active preview request to cancel.
    #[must_use]
    pub fn close_tab_switcher(&mut self) -> (Changes, Option<u32>) {
        if !self.tab_switcher.open {
            return (Changes::EMPTY, None);
        }
        let request = self.tab_switcher.request;
        self.tab_switcher.close();
        (Dirty::TabSwitcher.into(), (request != 0).then_some(request))
    }

    fn tab_switcher_page_tabs(&self) -> Vec<TabId> {
        use crate::model::tab_switcher::TAB_SWITCHER_PAGE_SIZE;
        let first = self.tab_switcher.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE;
        self.tab_switcher
            .tabs
            .iter()
            .skip(first)
            .take(TAB_SWITCHER_PAGE_SIZE)
            .copied()
            .collect()
    }

    pub(super) fn dismiss_switcher(&mut self) -> Changes {
        let changed = self.tab_switcher.open;
        self.tab_switcher.close();
        change(Dirty::TabSwitcher, changed)
    }

    pub(super) fn dismiss_preview(&mut self) -> Changes {
        change(Dirty::TabPreview, self.tab_preview.end())
    }
}

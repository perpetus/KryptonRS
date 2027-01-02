//! Commands on this window's tabs: the New Tab menu, tab search, closing tabs
//! in bulk, and what a tab's own buttons and middle click do.

use std::{num::NonZeroU32, rc::Rc};

use gpui::Context;
use kr_core::{
    core::{flags::Flags, geometry::Rect, ids::TabId},
    model::{
        layout::LayoutFlag,
        menu::{MenuKind, MenuTree},
        tabs::{TabCommand, TabFlag},
    },
    presentation::{
        clear_tabs::{all_unpinned_tabs, duplicate_tabs, idle_tabs, tabs_to_clear},
        menus::new_tab::{
            NewTabMenuAction, NewTabMenuLabels, NewTabMenuSource, new_tab_menu, new_tab_menu_action,
        },
    },
    state::store::MenuUpdate,
};
use kr_i18n::t;

use crate::{ShellSession, address::effects::dispatch_address_effects};

impl ShellSession {
    /// Runs a tab command for the current Space.
    pub fn run_tab_command(&mut self, command: TabCommand, cx: &mut Context<Self>) {
        if !self.presented {
            return;
        }
        let (tabs, pages) = (self.store.tabs(), self.store.multi_page());
        let space = self.store.workspaces().active();
        let mut closing = Vec::new();
        match command {
            TabCommand::Search => return self.open_tab_search(cx),
            TabCommand::CleanUp => idle_tabs(tabs, pages, space, &mut closing),
            TabCommand::CloseDuplicates => {
                duplicate_tabs(tabs, pages, self.store.containers(), space, &mut closing);
            }
            TabCommand::CloseAll => all_unpinned_tabs(tabs, pages, space, &mut closing),
        }
        self.close_tabs(closing, cx);
    }

    /// Runs the sidebar's Clear action.
    pub(crate) fn clear_tabs(&mut self, cx: &mut Context<Self>) {
        let mut closing = Vec::new();
        tabs_to_clear(
            self.store.tabs(),
            self.store.multi_page(),
            self.store.workspaces().active(),
            &mut closing,
        );
        self.close_tabs(closing, cx);
    }

    /// Closes `tabs`, opening a replacement first when none would remain.
    fn close_tabs(&self, tabs: Vec<TabId>, cx: &mut Context<Self>) {
        if tabs.is_empty() {
            return;
        }
        let open_replacement = tabs.len() == self.store.tabs().tabs().len();
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            if open_replacement {
                browser.new_tab(cx);
            }
            for tab in tabs {
                browser.close_tab(tab, cx);
            }
            drop(session.update(cx, |session, cx| {
                let _shown = session.show_notification(t!("tabs-cleared").to_string(), cx);
            }));
        });
    }

    /// Whether a middle click puts `tab` to sleep instead of closing it.
    pub(crate) fn middle_click_sleeps(&self, tab: TabId) -> bool {
        self.store
            .window()
            .prefs()
            .flags
            .has(LayoutFlag::MiddleClickSleep)
            && self.browser.can_sleep_tabs()
            && self.store.tabs().find(tab).is_some_and(|tab| {
                tab.flags.has(TabFlag::Pinned) || tab.flags.has(TabFlag::Favorite)
            })
    }

    /// Closes `tab`, or puts it to sleep when the setting says so.
    pub(crate) fn middle_click_tab(
        &mut self,
        tab: TabId,
        origin: kr_core::command::CommandOrigin,
        cx: &mut Context<Self>,
    ) {
        use kr_core::command::{UiCommand, tabs::TabAction};
        let sleeps = self.middle_click_sleeps(tab);
        let tab = self.focused_pane(tab);
        self.dispatch(
            UiCommand::Tabs(if sleeps {
                TabAction::Sleep(tab)
            } else {
                TabAction::Close(tab)
            }),
            origin,
            cx,
        );
    }

    /// Whether `tab` shows a way back to the page it was pinned on.
    pub(crate) fn can_reset_pinned_tab(&self, tab: TabId) -> bool {
        self.browser.can_reset_pinned_tabs()
            && self
                .store
                .tabs()
                .find(tab)
                .is_some_and(|tab| tab.flags.has(TabFlag::AwayFromPin))
    }

    pub(crate) fn reset_pinned_tab(&self, tab: TabId, cx: &mut Context<Self>) {
        let tab = self.focused_pane(tab);
        if self.can_reset_pinned_tab(tab) {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.reset_pinned_tab(tab, cx));
        }
    }

    pub(crate) fn toggle_tab_mute(&self, tab: TabId, cx: &mut Context<Self>) {
        let Some(current) = self.store.tabs().find(tab) else {
            return;
        };
        let mask = Flags::from(TabFlag::Muted);
        let values = if current.flags.has(TabFlag::Muted) {
            Flags::EMPTY
        } else {
            mask
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_tab_flags(tab, mask, values, cx));
    }

    /// A split's row stands for its active pane.
    fn focused_pane(&self, tab: TabId) -> TabId {
        self.store
            .multi_page()
            .split_for_tab(tab)
            .map_or(tab, |split| split.active)
    }

    fn open_tab_search(&mut self, cx: &mut Context<Self>) {
        let effects = self.store.open_tab_search();
        self.apply_changes(effects.changes, cx);
        dispatch_address_effects(self, effects, cx);
    }

    /// Asks the browser for its recently closed tabs, then shows the New Tab
    /// menu below `anchor`.
    pub(crate) fn request_new_tab_menu(&mut self, anchor: Rect, cx: &mut Context<Self>) {
        // The browser sends the catalog once asked and again when it changes.
        if self.store.browser_settings().shortcuts.is_empty() {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.request_shortcuts(cx));
        }
        self.request_menu(MenuKind::NewTab, 0, anchor, false, cx);
    }

    /// Handles a browser with no menu for `id`. The New Tab menu keeps the rows
    /// that need no browser data.
    pub fn menu_unavailable(&mut self, id: NonZeroU32, cx: &mut Context<Self>) -> MenuUpdate {
        let has_local_rows =
            self.is_new_tab_menu(id) && self.store.menu().is_some_and(|open| open.tree.is_none());
        if has_local_rows {
            self.show_menu(id, MenuTree::default(), cx)
        } else {
            self.dismiss_menu(id, cx)
        }
    }

    pub(super) fn is_new_tab_menu(&self, id: NonZeroU32) -> bool {
        self.store
            .menu()
            .is_some_and(|open| open.request.id == id && open.request.kind == MenuKind::NewTab)
    }

    /// Builds the New Tab menu around the browser's Library menu.
    pub(super) fn build_new_tab_menu(&mut self, browser: MenuTree) -> MenuTree {
        let source = NewTabMenuSource {
            tabs: self.store.tabs(),
            pages: self.store.multi_page(),
            containers: self.store.containers(),
            space: self.store.workspaces().active(),
            shortcuts: &self.store.browser_settings().shortcuts,
        };
        let labels = NewTabMenuLabels {
            search: t!("tabs-search").to_string(),
            open_tabs: t!("tabs-open-tabs").to_string(),
            recently_closed: t!("tabs-recently-closed").to_string(),
            clean_up: t!("tabs-clean-up").to_string(),
            close_duplicates: t!("tabs-close-duplicates").to_string(),
            close_all: t!("tabs-close-all").to_string(),
        };
        let (tree, tabs) = new_tab_menu(&source, labels, browser);
        self.new_tab_menu_tabs = tabs;
        tree
    }

    /// Runs a row the New Tab menu built itself. Browser rows return `false`.
    pub(super) fn invoke_new_tab_menu(&self, command_id: i32, cx: &mut Context<Self>) -> bool {
        let Some(action) = new_tab_menu_action(command_id, &self.new_tab_menu_tabs) else {
            return false;
        };
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| match action {
                NewTabMenuAction::Run(command) => session.run_tab_command(command, cx),
                NewTabMenuAction::Activate(tab) => {
                    session.dispatch(
                        kr_core::command::UiCommand::Tabs(
                            kr_core::command::tabs::TabAction::Activate(tab),
                        ),
                        kr_core::command::CommandOrigin::Menu,
                        cx,
                    );
                }
            }));
        });
        true
    }
}

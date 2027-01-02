//! Which tabs the next question brings along.

use crate::{
    core::ids::TabId,
    model::suggestions::Suggestion,
    presentation::tab_search::matching_tabs,
    state::{
        chat_pages::{ChatField, ChatPages},
        store::{Changes, Dirty, Store, change},
    },
};

fn is_web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

impl Store {
    /// The web page on screen, which a question can be about.
    #[must_use]
    pub fn page_on_screen(&self) -> Option<TabId> {
        self.tabs.active().filter(|tab| self.is_web_page(*tab))
    }

    fn is_web_page(&self, tab: TabId) -> bool {
        let tab = self.tabs.find(tab);
        tab.is_some_and(|tab| is_web_address(&tab.url))
    }

    /// A question for a new tab isn't about the page behind it.
    fn page_for(&self, field: ChatField) -> Option<TabId> {
        let elsewhere = field == ChatField::SearchBar && self.command_bar.launcher;
        self.page_on_screen().filter(|_| !elsewhere)
    }

    /// The tabs that come along with the next question, the page on screen
    /// first.
    #[must_use]
    pub fn chat_pages(&self, field: ChatField) -> Vec<TabId> {
        let mut pages = self.chat_panel.pages.with(self.page_for(field));
        pages.retain(|tab| self.is_web_page(*tab));
        pages
    }

    /// The page on screen, if the user left it out.
    #[must_use]
    pub fn page_left_out(&self, field: ChatField) -> Option<TabId> {
        let page = self.page_for(field)?;
        (!self.chat_pages(field).contains(&page)).then_some(page)
    }

    /// Whether the window has a page that a question could bring.
    #[must_use]
    pub fn has_tabs_to_bring(&self) -> bool {
        self.tabs.tabs().iter().any(|tab| is_web_address(&tab.url))
    }

    /// The tabs that a question could bring and that match `search`, the page
    /// on screen first and then the last used.
    #[must_use]
    pub fn tabs_to_bring(&self, search: &str) -> Vec<Suggestion> {
        let shown = self.page_on_screen();
        let mut rows = matching_tabs(&self.tabs, &self.multi_page, &self.recent_tabs, search);
        rows.retain(|row| row.tab.is_some_and(|tab| self.is_web_page(tab)));
        rows.sort_by_key(|row| row.tab != shown);
        rows
    }

    #[must_use]
    pub fn bring_page(&mut self, tab: TabId) -> Changes {
        self.change_pages(|pages, _| pages.bring(tab))
    }

    #[must_use]
    pub fn leave_out_page(&mut self, tab: TabId) -> Changes {
        self.change_pages(|pages, shown| pages.leave_out(tab, shown))
    }

    fn change_pages(&mut self, edit: impl FnOnce(&mut ChatPages, Option<TabId>)) -> Changes {
        let shown = self.page_on_screen();
        let before = self.chat_panel.pages.clone();
        edit(&mut self.chat_panel.pages, shown);
        change(Dirty::Agent, self.chat_panel.pages != before)
    }

    /// Forgets the choices of the chat before.
    #[must_use]
    pub fn reset_chat_pages(&mut self) -> Changes {
        self.change_pages(|pages, _| pages.reset())
    }
}

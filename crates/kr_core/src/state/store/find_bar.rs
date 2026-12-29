use crate::{
    model::find_bar::{FindAction, FindBar},
    state::{
        find_bar::{FindBarState, FindHistory},
        store::{Changes, Dirty, Store, change},
    },
};

impl Store {
    /// The bar that searches the page.
    #[must_use]
    pub const fn find_bar(&self) -> &FindBarState {
        &self.find_bar
    }

    #[must_use]
    pub fn show_find_bar(&mut self, bar: FindBar) -> Changes {
        change(Dirty::FindBar, self.find_bar.show(bar))
    }

    #[must_use]
    pub fn hide_find_bar(&mut self) -> Changes {
        change(Dirty::FindBar, self.find_bar.hide())
    }

    /// Notes what the user did in the bar before the browser hears of it.
    #[must_use]
    pub fn use_find_bar(&mut self, action: &FindAction) -> Changes {
        match action {
            FindAction::Search(query) => {
                change(Dirty::FindBar, self.find_bar.choose(query.options))
            }
            FindAction::Next { query, .. } | FindAction::Previous(query) => {
                self.find_bar.remember(&query.text);
                Changes::EMPTY
            }
            FindAction::Close | FindAction::Activate => {
                if let Some(text) = self.find_bar.open().map(|bar| bar.text.clone()) {
                    self.find_bar.remember(&text);
                }
                Changes::EMPTY
            }
            FindAction::Unavailable => self.hide_find_bar(),
            FindAction::Scroll(_) | FindAction::Focus(_) => Changes::EMPTY,
        }
    }

    /// What this window looked for before.
    pub const fn find_history(&mut self) -> &mut FindHistory {
        self.find_bar.history()
    }
}

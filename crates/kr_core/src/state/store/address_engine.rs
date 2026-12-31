//! The current search engine in the address field.

use crate::{
    model::browser_services::SearchEngine, presentation::address_engine::present_address_engine,
    state::store::Store,
};

impl Store {
    /// The default engine shown in the open address field.
    #[must_use]
    pub fn address_engine(&self) -> Option<&SearchEngine> {
        present_address_engine(&self.command_bar, &self.browser_services)
    }
}

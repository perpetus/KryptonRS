//! Changing the default search engine from the address field.

use crate::{
    core::ids::SearchEngineId,
    presentation::address_engines::{AddressEngines, present_address_engines},
    state::store::Store,
};

impl Store {
    /// The engine that the open address field shows, and the ones it offers.
    #[must_use]
    pub fn address_engines(&self) -> Option<AddressEngines<'_>> {
        present_address_engines(
            &self.command_bar,
            &self.browser_services,
            self.settings.capabilities.search_editable,
        )
    }

    /// Whether `engine` can take over from the current one. The browser reports
    /// the change, so nothing changes here.
    #[must_use]
    pub fn can_choose_address_engine(&self, engine: SearchEngineId) -> bool {
        self.address_engines().is_some_and(|engines| {
            engines.can_change
                && engines.current.id != engine
                && engines.choices().any(|choice| choice.id == engine)
        })
    }
}

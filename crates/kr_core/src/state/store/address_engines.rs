//! Changing the default search engine from the address field.

use crate::{
    core::ids::SearchEngineId,
    presentation::address_engines::{
        AddressEngines, present_address_engines, present_default_engine,
    },
    state::store::Store,
};

impl Store {
    /// Set once, before the window draws: the address field offers a choice
    /// whether or not Settings was ever open.
    pub const fn set_engines_editable(&mut self, editable: bool) {
        self.browser_services.engines_editable = editable;
    }

    /// The engine that the open address field shows, and the ones it offers.
    #[must_use]
    pub fn address_engines(&self) -> Option<AddressEngines<'_>> {
        present_address_engines(&self.command_bar, &self.browser_services)
    }

    /// The engine that a closed search bar shows.
    #[must_use]
    pub fn default_engine(&self) -> Option<AddressEngines<'_>> {
        present_default_engine(&self.browser_services)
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

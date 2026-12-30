//! The search engine behind the address field and the ones it offers.

use crate::{
    model::browser_services::{SearchEngine, SearchEngineFlag},
    state::{browser_services_state::BrowserServicesState, command_bar::CommandBarState},
};

/// What the field's leading icon shows and opens.
#[derive(Clone, Copy, Debug)]
pub struct AddressEngines<'a> {
    /// The engine that answers what is typed.
    pub current: &'a SearchEngine,
    /// Whether the icon opens a menu of engines.
    pub can_change: bool,
    engines: &'a [SearchEngine],
}

impl<'a> AddressEngines<'a> {
    /// The engines of the menu, in the browser's order.
    pub fn choices(&self) -> impl Iterator<Item = &'a SearchEngine> + use<'a> {
        self.engines.iter().filter(|engine| offered(engine))
    }
}

fn offered(engine: &SearchEngine) -> bool {
    engine.in_address_menu || engine.flags.has(SearchEngineFlag::Default)
}

/// Nothing while the field searches the open tabs or a site that a bang named,
/// or before the browser has listed its engines.
#[must_use]
pub fn present_address_engines<'a>(
    bar: &CommandBarState,
    services: &'a BrowserServicesState,
    editable: bool,
) -> Option<AddressEngines<'a>> {
    if !bar.open || bar.tab_search || bar.keyword.is_some() {
        return None;
    }
    let current = services.find_search_engine(services.default_engine()?)?;
    let engines = services.engines();
    Some(AddressEngines {
        current,
        can_change: editable
            && !services.search_managed()
            && engines.iter().filter(|engine| offered(engine)).count() > 1,
        engines,
    })
}

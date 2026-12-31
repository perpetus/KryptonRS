//! The search engine behind the address field.

use crate::{
    model::browser_services::SearchEngine,
    state::{browser_services_state::BrowserServicesState, command_bar::CommandBarState},
};

/// Nothing while the field searches the open tabs or a site named by a bang,
/// or before the browser has listed its engines.
#[must_use]
pub fn present_address_engine<'a>(
    bar: &CommandBarState,
    services: &'a BrowserServicesState,
) -> Option<&'a SearchEngine> {
    if !bar.open || bar.tab_search || bar.keyword.is_some() {
        return None;
    }
    services.find_search_engine(services.default_engine()?)
}

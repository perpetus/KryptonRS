//! Changing the default search engine from the address field.

use std::rc::Rc;

use gpui::Context;
use kr_core::core::ids::SearchEngineId;

use super::ShellSession;

impl ShellSession {
    /// Asks the browser to search with `engine` from now on. It reports the new
    /// default back and searches again for what the field holds.
    pub fn choose_address_engine(&self, engine: SearchEngineId, cx: &mut Context<Self>) {
        if !self.store.can_choose_address_engine(engine) {
            return;
        }
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_default_search_engine(engine, cx));
    }
}

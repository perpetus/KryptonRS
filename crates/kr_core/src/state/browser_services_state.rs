use crate::core::{
    flags::{Flag, Flags},
    ids::SearchEngineId,
    result::{Error, ErrorCode, Result},
};
use crate::model::browser_services::{DefaultBrowserFlag, SearchEngine, SearchEngineFlag};

/// Browser-wide services shared by onboarding and settings.
#[derive(Debug, Default)]
pub struct BrowserServicesState {
    engines: Vec<SearchEngine>,
    /// Whether the browser takes a new default engine from this window.
    pub engines_editable: bool,
    pub default_browser: Flags<DefaultBrowserFlag>,
    pub default_browser_known: bool,
    pub revision: u64,
}

impl BrowserServicesState {
    /// Applies an authoritative default-browser snapshot.
    pub fn set_default_browser(&mut self, flags: Flags<DefaultBrowserFlag>) -> Result {
        use DefaultBrowserFlag::{CanSet, IsDefault, Managed, Pending};
        let known = IsDefault.bits() | CanSet.bits() | Managed.bits() | Pending.bits();
        if flags.bits() & !known != 0 {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid default browser state",
            ));
        }
        self.default_browser = flags;
        self.default_browser_known = true;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Browser engines in published order, stable for equal ranks.
    #[must_use]
    pub fn engines(&self) -> &[SearchEngine] {
        &self.engines
    }

    /// Looks up a browser engine without copying it.
    #[must_use]
    pub fn find_search_engine(&self, id: SearchEngineId) -> Option<&SearchEngine> {
        self.engines.iter().find(|engine| engine.id == id)
    }

    /// Updates one engine and clears the old default if this one is selected.
    pub fn upsert_search_engine(&mut self, value: SearchEngine) -> Result {
        let known = SearchEngineFlag::Default.bits() | SearchEngineFlag::Managed.bits();
        if value.name.is_empty() || value.flags.bits() & !known != 0 {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid search engine",
            ));
        }
        if value.flags.has(SearchEngineFlag::Default) {
            for engine in &mut self.engines {
                engine.flags.set(SearchEngineFlag::Default, false);
            }
        }
        if let Some(engine) = self.engines.iter_mut().find(|engine| engine.id == value.id) {
            *engine = value;
        } else {
            self.engines.push(value);
        }
        self.engines.sort_by_key(|engine| engine.order);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Removes an engine from the authoritative catalog.
    pub fn remove_search_engine(&mut self, id: SearchEngineId) -> Result {
        let index = self
            .engines
            .iter()
            .position(|engine| engine.id == id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown search engine"))?;
        self.engines.remove(index);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Returns the browser's current default engine, if supplied.
    #[must_use]
    pub fn default_engine(&self) -> Option<SearchEngineId> {
        self.engines
            .iter()
            .find(|engine| engine.flags.has(SearchEngineFlag::Default))
            .map(|engine| engine.id)
    }

    /// Whether search choices are managed by browser policy.
    #[must_use]
    pub fn search_managed(&self) -> bool {
        self.engines
            .iter()
            .any(|engine| engine.flags.has(SearchEngineFlag::Managed))
    }
}

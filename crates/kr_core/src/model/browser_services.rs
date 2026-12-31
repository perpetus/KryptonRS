use crate::core::{
    flags::{Flag, Flags},
    ids::{ImageId, SearchEngineId},
};

/// Default-browser status and available operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum DefaultBrowserFlag {
    IsDefault = 1 << 0,
    CanSet = 1 << 1,
    Managed = 1 << 2,
    Pending = 1 << 3,
}

impl Flag for DefaultBrowserFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Default selection and policy status of a search engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SearchEngineFlag {
    Default = 1 << 0,
    Managed = 1 << 1,
}

impl Flag for SearchEngineFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A browser-published search engine in the settings and onboarding catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchEngine {
    pub id: SearchEngineId,
    pub flags: Flags<SearchEngineFlag>,
    pub order: u32,
    pub name: String,
    pub keyword: String,
    pub icon: Option<ImageId>,
    /// Offered in the address field, not only in Settings.
    pub in_address_menu: bool,
}

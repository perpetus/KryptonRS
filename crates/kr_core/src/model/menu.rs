use crate::core::{
    color::Color,
    ids::{ActionId, ImageId},
};
use crate::model::menu_metadata::{MenuItemMetadata, MenuMetadataFlag};

/// Row kind in a browser menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum MenuItemType {
    #[default]
    Command = 0,
    Check = 1,
    Radio = 2,
    Separator = 3,
    Submenu = 4,
    Title = 5,
    Header = 6,
    Controls = 7,
    Grid = 8,
    Section = 9,
    Footer = 10,
    More = 11,
}

/// Identifies a semantic icon role from the icon manifests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconRole(pub &'static str);

/// A semantic menu icon and its orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuIcon {
    pub role: IconRole,
    pub mirror: bool,
}

/// A browser menu row. Labels on this record are browser-provided data.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub command_id: i32,
    pub kind: MenuItemType,
    pub enabled: bool,
    pub checked: bool,
    pub keep_open: bool,
    pub label: String,
    pub accelerator: String,
    pub access_key: Option<char>,
    pub icon: Option<ImageId>,
    pub submenu: Option<usize>,
    pub glyph: String,
    pub metadata: Option<MenuItemMetadata>,
    pub badge: String,
    pub badge_color: Color,
    pub reorderable_extension: Option<ActionId>,
    pub role_icon: Option<MenuIcon>,
    pub more: bool,
    pub glyph_color: Option<Color>,
}

impl Default for MenuItem {
    fn default() -> Self {
        Self {
            command_id: 0,
            kind: MenuItemType::Command,
            enabled: true,
            checked: false,
            keep_open: false,
            label: String::new(),
            accelerator: String::new(),
            access_key: None,
            icon: None,
            submenu: None,
            glyph: String::new(),
            metadata: None,
            badge: String::new(),
            badge_color: Color::default(),
            reorderable_extension: None,
            role_icon: None,
            more: false,
            glyph_color: None,
        }
    }
}

impl MenuItem {
    /// A row with no host metadata is visible.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.metadata
            .as_ref()
            .is_none_or(|metadata| metadata.flags.has(MenuMetadataFlag::Visible))
    }

    /// Text at the row's trailing edge: the host's own, such as when a tab was
    /// closed, or else the shortcut.
    #[must_use]
    pub fn trailing_text(&self) -> &str {
        self.minor_text().unwrap_or(&self.accelerator)
    }

    /// The host's text for the trailing edge, if it has one.
    #[must_use]
    pub fn minor_text(&self) -> Option<&str> {
        self.metadata
            .as_ref()
            .map(|metadata| metadata.minor_text.as_str())
            .filter(|text| !text.is_empty())
    }
}

/// The first menu is the root. Submenu indices refer to the same list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuTree {
    pub menus: Vec<Vec<MenuItem>>,
    pub panel: bool,
    pub full_context_menu: bool,
    pub page_context: bool,
    pub page_navigation_safe: bool,
    pub page_can_go_back: bool,
    pub page_can_go_forward: bool,
}

/// The menu requested by a browser or UI action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MenuKind {
    App = 0,
    Tab = 1,
    BackHistory = 2,
    ForwardHistory = 3,
    Reload = 4,
    Action = 5,
    Sidebar = 6,
    Space = 7,
    Settings = 8,
    Theme = 9,
    Create = 10,
    Page = 11,
    Workspaces = 12,
    Library = 13,
    SiteData = 14,
    SidebarLayout = 15,
    Security = 16,
    Download = 17,
    LibraryItem = 18,
    QuickWindowSpaces = 19,
    QuickWindowProfiles = 20,
    /// Built locally. It never goes to the browser menu provider.
    NewTabContainers = 21,
    /// Built locally around the browser's Library menu, which holds the
    /// recently closed tabs. The bridge requests [`Self::Library`] for it.
    NewTab = 22,
    /// Built locally for the inbox preview. It never goes to the browser.
    Inbox = 23,
}

/// Which sidebar area opened a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum SidebarZone {
    Frame,
    Tabs,
    Essentials,
}

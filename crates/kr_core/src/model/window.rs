use crate::core::{
    color::Color,
    flags::{Flag, Flags},
    geometry::Rect,
    ids::{ActionId, SpaceId, TabId},
};

/// Shared theme properties reported by the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub incognito: bool,
    pub high_contrast: bool,
    pub accent: Color,
}

/// Window presentation flags from the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WindowFlag {
    Active = 1 << 0,
    Maximized = 1 << 1,
    Fullscreen = 1 << 2,
    TabFullscreen = 1 << 3,
    Quick = 1 << 4,
    ContentRows = 1 << 5,
    /// Placed against edges of the screen or of another window.
    Tiled = 1 << 6,
}

impl Flag for WindowFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Client bounds and scaling for one window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    pub flags: Flags<WindowFlag>,
    pub scale_factor: f32,
    pub client: Rect,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            flags: Flags::EMPTY,
            scale_factor: 1.0,
            client: Rect::default(),
        }
    }
}

impl WindowState {
    /// Whether the window lies free on the desktop, so that its corners show.
    #[must_use]
    pub fn shows_corners(&self) -> bool {
        let filling = Flags::from(WindowFlag::Maximized)
            | WindowFlag::Fullscreen.into()
            | WindowFlag::TabFullscreen.into()
            | WindowFlag::Tiled.into();
        !self.flags.has_any(filling)
    }
}

/// Who draws the window buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptionSource {
    /// The system, in every look.
    #[default]
    System,
    /// The system in Krypton's own look, and the interface in the others.
    ByLook,
    /// The interface, in every look.
    Interface,
}

/// Areas that must be reserved for the native title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NativeTitleBarMetrics {
    pub enabled: bool,
    pub source: CaptionSource,
    pub height: f32,
    pub left_inset: f32,
    pub right_inset: f32,
}

/// Shortcuts and profile context for a quick window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickWindowInfo {
    pub space: Option<SpaceId>,
    pub space_short_name: String,
    pub promote_shortcut: String,
    pub close_shortcut: String,
    pub show_intro: bool,
    pub notices_available: bool,
    pub profile_name: String,
    pub profile_glyph: String,
    pub address_only: bool,
}

/// A request sent to the window owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WindowCommand {
    Minimize = 0,
    ToggleMaximize = 1,
    Close = 2,
}

/// A stable element the browser can attach a popup to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Element {
    Address = 1,
    SecurityChip,
    Back,
    Forward,
    Reload,
    NewTab,
    AppMenu,
    Sidebar,
    Toolbar,
    SidebarToggle,
    Library,
    Create,
    Workspace,
    CompactMode,
}

/// Identifies the element, action or tab that owns an anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorTarget {
    Element(Element),
    Action(ActionId),
    Tab(TabId),
}

/// Bounds of a popup anchor in window client DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub target: AnchorTarget,
    pub bounds: Rect,
    pub visible: bool,
}

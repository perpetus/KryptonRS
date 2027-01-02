use crate::core::flags::{Flag, Flags};
use crate::model::{
    appearance_controls::{
        AnimationSpeed, AppearanceControls, CornerStyle, ReduceMotion, RowHeight,
    },
    glass::GlassMode,
};

/// Preferred window colour scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorScheme {
    #[default]
    System = 0,
    Light = 1,
    Dark = 2,
}

/// Background material for menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum MenuMaterialKind {
    #[default]
    Default = 0,
    Solid = 1,
    Mica = 2,
    Acrylic = 3,
    AcrylicThin = 4,
}

/// Spacing preference for browser menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MenuDensity {
    Minimal,
    #[default]
    Compact,
    Normal,
}

/// Browser choice of icon pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum IconPack {
    #[default]
    Fluent = 0,
    Lucide = 1,
    Phosphor = 2,
    Tabler = 3,
    Radix = 4,
}

/// Material for the browser window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum WindowMaterialKind {
    #[default]
    Solid = 0,
    Mica = 1,
    MicaAlt = 2,
    Acrylic = 3,
}

/// Browser icon choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum BrowserIcon {
    #[default]
    Default = 0,
    ClassicBlue = 1,
    BlackGold = 2,
    IridescentPearl = 3,
    NeonPurple = 4,
    EmeraldTeal = 5,
    RubyRed = 6,
    SunsetOrange = 7,
    RosePink = 8,
    IcyChrome = 9,
    CosmicGalaxy = 10,
}

/// When to move the address search out of the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchBarBehavior {
    Normal,
    FloatingOnType,
    AlwaysFloating,
}

/// Action taken by the new-tab control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NewTabBehavior {
    SearchBar = 0,
    /// Krypton's own page: its mark and the search bar.
    KryptonPage = 1,
    /// The browser's page, with shortcuts.
    StandardPage = 2,
}

/// Appearance choices. Bits 9 and 10 are reserved for the excluded panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AppearanceFlag {
    HideHoverImages = 1 << 0,
    HideHoverMemory = 1 << 1,
    AttachedSearchBar = 1 << 2,
    SearchBarFloatingOnType = 1 << 3,
    SearchBarMenuBackdrop = 1 << 4,
    NewTabPage = 1 << 5,
    SwitcherAwakeOnly = 1 << 6,
    FullColorSleepingTabs = 1 << 7,
    HideShadows = 1 << 8,
    HideAddressGlow = 1 << 11,
    BrowserIconAvailable = 1 << 12,
    ShortcutSymbols = 1 << 13,
    MonochromeIcons = 1 << 14,
    WindowsAccent = 1 << 15,
    MinimalMenus = 1 << 16,
    NormalMenus = 1 << 17,
    HideDefaultContainerMarkers = 1 << 18,
    StandardNewTabPage = 1 << 19,
}

impl Flag for AppearanceFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The number of icon packs.
pub const ICON_PACK_COUNT: usize = IconPack::Radix as usize + 1;
/// The number of browser icons, including the default.
pub const BROWSER_ICON_COUNT: usize = BrowserIcon::CosmicGalaxy as usize + 1;

impl WindowMaterialKind {
    /// Native materials need compositor support from the platform.
    #[must_use]
    pub const fn is_native(self) -> bool {
        !matches!(self, Self::Solid)
    }
}

/// Minimal takes precedence when the browser sets both density flags.
#[must_use]
pub fn menu_density_of(flags: Flags<AppearanceFlag>) -> MenuDensity {
    if flags.has(AppearanceFlag::MinimalMenus) {
        MenuDensity::Minimal
    } else if flags.has(AppearanceFlag::NormalMenus) {
        MenuDensity::Normal
    } else {
        MenuDensity::Compact
    }
}

/// Resolves the new-tab action from the available preferences.
#[must_use]
pub fn selected_new_tab_behavior(prefs: &AppearancePrefs) -> NewTabBehavior {
    if !prefs.flags.has(AppearanceFlag::NewTabPage) {
        NewTabBehavior::SearchBar
    } else if prefs.flags.has(AppearanceFlag::StandardNewTabPage) {
        NewTabBehavior::StandardPage
    } else {
        NewTabBehavior::KryptonPage
    }
}

/// Resolve the address editor placement preference in browser priority order.
#[must_use]
pub fn selected_search_bar_behavior(prefs: &AppearancePrefs) -> SearchBarBehavior {
    if prefs.flags.has(AppearanceFlag::AttachedSearchBar) {
        SearchBarBehavior::Normal
    } else if prefs.flags.has(AppearanceFlag::SearchBarFloatingOnType) {
        SearchBarBehavior::FloatingOnType
    } else {
        SearchBarBehavior::AlwaysFloating
    }
}

/// Browser-owned preferences for the window's appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppearancePrefs {
    pub scheme: ColorScheme,
    pub menu_material: MenuMaterialKind,
    pub flags: Flags<AppearanceFlag>,
    pub icon_pack: IconPack,
    pub glass_mode: GlassMode,
    pub window_material: WindowMaterialKind,
    pub browser_icon: BrowserIcon,
    pub customization: AppearanceControls,
}

/// An appearance edit carrying the value accepted by the chosen control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceEdit {
    ColorScheme(ColorScheme),
    MenuMaterial(MenuMaterialKind),
    HoverImages(bool),
    HoverMemory(bool),
    IconPack(IconPack),
    GlassMode(GlassMode),
    SearchBarBehavior(SearchBarBehavior),
    SearchBarMenuBackdrop(bool),
    ShowAddressGlow(bool),
    NewTabBehavior(NewTabBehavior),
    SwitcherAwakeOnly(bool),
    GraySleepingTabs(bool),
    ShowShadows(bool),
    WindowMaterial(WindowMaterialKind),
    BrowserIcon(BrowserIcon),
    ShortcutSymbols(bool),
    TwoToneIcons(bool),
    WindowsAccent(bool),
    MenuDensity(MenuDensity),
    CornerStyle(CornerStyle),
    RowHeight(RowHeight),
    ReduceMotion(ReduceMotion),
    AnimationSpeed(AnimationSpeed),
    InterfaceFontSize(u32),
    ChromeOpacity(u32),
    ShowDefaultContainerMarkers(bool),
}

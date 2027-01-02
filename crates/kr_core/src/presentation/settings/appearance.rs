//! Settings choice order and edits for the window's appearance.

use crate::core::result::{Error, ErrorCode, Result};
use crate::model::{
    appearance::{
        AppearanceEdit, AppearanceFlag, AppearancePrefs, ColorScheme, MenuDensity,
        MenuMaterialKind, NewTabBehavior, SearchBarBehavior,
    },
    glass::GlassMode,
    look::InterfaceLook,
    ui_text::{glass::GlassText, settings::SettingsText, theme::ThemeText},
};
use crate::presentation::appearance_controls::edit_appearance_controls;

/// Color-scheme options in the source order.
pub const SETTINGS_COLOR_SCHEMES: [(ColorScheme, ThemeText); 3] = [
    (ColorScheme::System, ThemeText::ThemeSystem),
    (ColorScheme::Light, ThemeText::ThemeLight),
    (ColorScheme::Dark, ThemeText::ThemeDark),
];

/// The looks a user can choose.
pub const SETTINGS_LOOKS: [(InterfaceLook, SettingsText); 5] = [
    (InterfaceLook::System, SettingsText::InterfaceLookSystem),
    (InterfaceLook::Windows, SettingsText::InterfaceLookWindows),
    (InterfaceLook::MacOs, SettingsText::InterfaceLookMacOs),
    (InterfaceLook::Gnome, SettingsText::InterfaceLookGnome),
    (InterfaceLook::Plasma, SettingsText::InterfaceLookPlasma),
];

/// Menu materials in the source order.
pub const SETTINGS_MENU_MATERIALS: [(MenuMaterialKind, SettingsText); 5] = [
    (MenuMaterialKind::Default, SettingsText::MaterialDefault),
    (MenuMaterialKind::Solid, SettingsText::MaterialSolid),
    (MenuMaterialKind::Mica, SettingsText::MaterialMica),
    (MenuMaterialKind::Acrylic, SettingsText::MaterialAcrylic),
    (
        MenuMaterialKind::AcrylicThin,
        SettingsText::MaterialAcrylicThin,
    ),
];

/// Liquid glass choices, from none to the most.
pub const SETTINGS_GLASS_MODES: [(GlassMode, GlassText); 3] = [
    (GlassMode::Off, GlassText::GlassOff),
    (GlassMode::Performance, GlassText::GlassPerformance),
    (GlassMode::Quality, GlassText::GlassQuality),
];

/// Apply one edit. Browser availability gates icon selection and customization.
pub fn edit_appearance(
    mut prefs: AppearancePrefs,
    edit: AppearanceEdit,
) -> Result<AppearancePrefs> {
    use AppearanceEdit as Edit;
    use AppearanceFlag as Flag;

    let flags = &mut prefs.flags;
    match edit {
        Edit::ColorScheme(value) => prefs.scheme = value,
        Edit::MenuMaterial(value) => prefs.menu_material = value,
        Edit::HoverImages(show) => flags.set(Flag::HideHoverImages, !show),
        Edit::HoverMemory(show) => flags.set(Flag::HideHoverMemory, !show),
        Edit::IconPack(value) => prefs.icon_pack = value,
        Edit::GlassMode(value) => prefs.glass_mode = value,
        Edit::SearchBarBehavior(value) => {
            flags.set(Flag::AttachedSearchBar, value == SearchBarBehavior::Normal);
            flags.set(
                Flag::SearchBarFloatingOnType,
                value == SearchBarBehavior::FloatingOnType,
            );
        }
        Edit::SearchBarMenuBackdrop(on) => flags.set(Flag::SearchBarMenuBackdrop, on),
        Edit::ShowAddressGlow(show) => flags.set(Flag::HideAddressGlow, !show),
        Edit::NewTabBehavior(value) => {
            flags.set(Flag::NewTabPage, value != NewTabBehavior::SearchBar);
            // A new tab page can still open in other ways, so the search bar
            // leaves it as it was.
            if value != NewTabBehavior::SearchBar {
                flags.set(
                    Flag::StandardNewTabPage,
                    value == NewTabBehavior::StandardPage,
                );
            }
        }
        Edit::SwitcherAwakeOnly(on) => flags.set(Flag::SwitcherAwakeOnly, on),
        Edit::GraySleepingTabs(gray) => flags.set(Flag::FullColorSleepingTabs, !gray),
        Edit::ShowShadows(show) => flags.set(Flag::HideShadows, !show),
        Edit::WindowMaterial(value) => prefs.window_material = value,
        Edit::BrowserIcon(value) => {
            if !flags.has(Flag::BrowserIconAvailable) {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Invalid browser icon",
                ));
            }
            prefs.browser_icon = value;
        }
        Edit::ShortcutSymbols(on) => flags.set(Flag::ShortcutSymbols, on),
        Edit::TwoToneIcons(on) => flags.set(Flag::MonochromeIcons, !on),
        Edit::WindowsAccent(on) => flags.set(Flag::WindowsAccent, on),
        Edit::ShowDefaultContainerMarkers(show) => {
            flags.set(Flag::HideDefaultContainerMarkers, !show);
        }
        Edit::MenuDensity(value) => {
            flags.set(Flag::MinimalMenus, value == MenuDensity::Minimal);
            flags.set(Flag::NormalMenus, value == MenuDensity::Normal);
        }
        Edit::CornerStyle(_)
        | Edit::RowHeight(_)
        | Edit::ReduceMotion(_)
        | Edit::AnimationSpeed(_)
        | Edit::InterfaceFontSize(_)
        | Edit::ChromeOpacity(_) => return edit_appearance_controls(prefs, edit),
    }
    Ok(prefs)
}

//! Applies the browser's appearance preferences and interface font to the
//! GPUI [`Theme`] global, as `NativeAppearance` and `NativeTypography` do for
//! every native surface: corners, row height, menu density, motion, shadows,
//! icon pack, two-tone icons, font size, and the interface font family.

use gpui::App;
use kr_core::{
    model::{
        appearance::{
            AppearanceFlag, AppearancePrefs, IconPack as CoreIconPack,
            MenuDensity as CoreMenuDensity, menu_density_of,
        },
        appearance_controls::{
            AnimationSpeed, CornerStyle as CoreCornerStyle, ReduceMotion as CoreReduceMotion,
            RowHeight as CoreRowHeight,
        },
    },
    state::store::Store,
};
use kr_ui::{
    ActiveTheme as _, AppearanceSettings, BUNDLED_FONTS, BundledFontLoader, BundledFontState,
    CornerStyle, IconPack, MenuDensity, MotionSpeed, ReduceMotion, RowHeight, Theme, Typography,
};

/// The theme customization the browser's appearance preferences select.
#[must_use]
pub(crate) fn customization_of(prefs: &AppearancePrefs) -> AppearanceSettings {
    let controls = prefs.customization;
    AppearanceSettings {
        corners: match controls.corners {
            CoreCornerStyle::Rounded => CornerStyle::Rounded,
            CoreCornerStyle::Square => CornerStyle::Square,
            CoreCornerStyle::Subtle => CornerStyle::Subtle,
            CoreCornerStyle::Round => CornerStyle::Round,
        },
        rows: match controls.rows {
            CoreRowHeight::Regular => RowHeight::Regular,
            CoreRowHeight::Compact => RowHeight::Compact,
            CoreRowHeight::Spacious => RowHeight::Spacious,
        },
        menu_density: match menu_density_of(prefs.flags) {
            CoreMenuDensity::Minimal => MenuDensity::Minimal,
            CoreMenuDensity::Compact => MenuDensity::Compact,
            CoreMenuDensity::Normal => MenuDensity::Normal,
        },
        motion_speed: match controls.animation_speed {
            AnimationSpeed::Standard => MotionSpeed::Standard,
            AnimationSpeed::Slow => MotionSpeed::Slow,
            AnimationSpeed::Quick => MotionSpeed::Quick,
        },
        reduce_motion: match controls.reduce_motion {
            CoreReduceMotion::System => ReduceMotion::System,
            CoreReduceMotion::Always => ReduceMotion::Always,
            CoreReduceMotion::Never => ReduceMotion::Never,
        },
        show_shadows: !prefs.flags.has(AppearanceFlag::HideShadows),
        icon_pack: match prefs.icon_pack {
            CoreIconPack::Fluent => IconPack::Fluent,
            CoreIconPack::Lucide => IconPack::Lucide,
            CoreIconPack::Phosphor => IconPack::Phosphor,
            CoreIconPack::Tabler => IconPack::Tabler,
            CoreIconPack::Radix => IconPack::Radix,
        },
        two_tone_icons: !prefs.flags.has(AppearanceFlag::MonochromeIcons),
        font_size: (controls.font_size != 0).then_some(controls.font_size),
    }
}

/// Typography for the browser-selected interface font.
///
/// No selection keeps Krypton's default families. A bundled font is verified
/// and registered off the UI thread first and stays on the default until it is
/// ready; a failed one keeps the default without a retry. Any other family is
/// an installed font that text shaping resolves by name.
pub(crate) fn interface_typography(font: Option<&str>, cx: &mut App) -> Typography {
    let base = Typography::krypton();
    let Some(name) = font.filter(|name| !name.is_empty()) else {
        return base;
    };
    let bundled = BUNDLED_FONTS.iter().find(|spec| {
        spec.name.eq_ignore_ascii_case(name) || spec.family.eq_ignore_ascii_case(name)
    });
    match bundled {
        Some(spec) => match BundledFontLoader::ensure_loaded(spec.family, cx) {
            BundledFontState::Ready => base.with_interface_family(spec.family),
            BundledFontState::Unloaded | BundledFontState::Loading | BundledFontState::Failed => {
                base
            }
        },
        None => base.with_interface_family(name.to_owned()),
    }
}

/// Rebuilds the theme global when the store's appearance or interface font
/// selects different customization or typography. Returns whether it changed.
pub(crate) fn sync_theme_appearance(store: &Store, cx: &mut App) -> bool {
    let settings = store.settings();
    let customization = customization_of(settings.appearance());
    let typography = interface_typography(settings.interface_font(), cx);
    let theme = cx.theme();
    if theme.customization == customization && theme.typography == typography {
        return false;
    }
    let mut next = theme.clone();
    next.typography = typography;
    cx.set_global::<Theme>(next.with_customization(customization));
    true
}

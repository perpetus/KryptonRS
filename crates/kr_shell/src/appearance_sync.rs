//! Applies the browser's appearance preferences and interface font to the
//! GPUI [`Theme`] global, as `NativeAppearance` and `NativeTypography` do for
//! every native surface: corners, row height, menu density, motion, shadows,
//! icon pack, two-tone icons, font size, the interface font family, and the
//! desktop look.

use gpui::{App, px};
use kr_core::{
    metrics::look::ChromeMetrics,
    model::{
        appearance::{
            AppearanceFlag, AppearancePrefs, IconPack as CoreIconPack,
            MenuDensity as CoreMenuDensity, menu_density_of,
        },
        appearance_controls::{
            AnimationSpeed, CornerStyle as CoreCornerStyle, ReduceMotion as CoreReduceMotion,
            RowHeight as CoreRowHeight,
        },
        look::ResolvedLook,
    },
};
use kr_ui::{
    Appearance, AppearanceSettings, BUNDLED_FONTS, BundledFontLoader, BundledFontState,
    CornerStyle, IconPack, Look, MenuDensity, MotionSpeed, Radii, ReduceMotion, RowHeight, Spacing,
    Theme, ThemeInputs, Typography,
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
/// No selection keeps the look's own family. A bundled font is verified
/// and registered off the UI thread first and stays on the look's until it is
/// ready; a failed one keeps the look's without a retry. Any other family is
/// an installed font that text shaping resolves by name.
pub(crate) fn interface_typography(font: Option<&str>, look: Look, cx: &mut App) -> Typography {
    let Some(name) = font.filter(|name| !name.is_empty()) else {
        return Typography::of_look(look, cx);
    };
    let base = Typography::krypton();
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

/// The theme's half of a look.
#[must_use]
pub const fn theme_look(look: ResolvedLook) -> Look {
    match look {
        ResolvedLook::Windows => Look::Windows,
        ResolvedLook::MacOs => Look::MacOs,
        ResolvedLook::Gnome => Look::Gnome,
        ResolvedLook::Plasma => Look::Plasma,
    }
}

/// The layout's half of the theme's look.
#[must_use]
pub(crate) const fn look_metrics(look: Look) -> &'static ChromeMetrics {
    match look {
        Look::Windows => ResolvedLook::Windows,
        Look::MacOs => ResolvedLook::MacOs,
        Look::Gnome => ResolvedLook::Gnome,
        Look::Plasma => ResolvedLook::Plasma,
    }
    .metrics()
}

/// The look's spacing and corners, with the sizes that the layout maths uses
/// taken from it.
fn chrome_sizes(look: ResolvedLook) -> (Spacing, Radii) {
    let (spacing, radii) = theme_look(look)
        .style()
        .map_or((Spacing::KRYPTON, Radii::KRYPTON), |style| {
            (style.spacing, style.corners.radii())
        });
    let metrics = look.metrics();
    (
        Spacing {
            sidebar_padding: px(metrics.sidebar_padding),
            header_height: px(metrics.header_height),
            single_header_height: px(metrics.single_header_height),
            toolbar_height: px(metrics.toolbar_height),
            tab_height: px(metrics.tab_height),
            button_size: px(metrics.button_size),
            button_margin: px(metrics.button_margin),
            ..spacing
        },
        Radii {
            card: px(metrics.card_radius),
            compact_page: px(metrics.compact_page_radius),
            minimal_page: px(metrics.minimal_page_radius),
            ..radii
        },
    )
}

/// What a window's theme was resolved from; it is rebuilt when this changes.
#[derive(PartialEq)]
pub(crate) struct ThemeSurfaceKey(ThemeInputs);

impl ThemeSurfaceKey {
    pub(crate) fn resolve(session: &crate::ShellSession, host_theme: bool, cx: &mut App) -> Self {
        let store = session.store();
        let settings = store.settings();
        let prefs = settings.appearance();
        let mut system = cx.global::<Theme>().system;
        system.high_contrast |= store.window().theme.high_contrast;
        let presented = kr_core::presentation::theme::present_theme(
            store.window(),
            prefs,
            store.workspaces(),
            session.active_workspace_theme(),
        );
        let appearance = if host_theme {
            if presented.dark {
                Appearance::Dark
            } else {
                Appearance::Light
            }
        } else {
            cx.global::<Theme>().appearance
        };
        let workspace = if system.high_contrast {
            None
        } else {
            presented.workspace.and_then(|theme| {
                theme
                    .points
                    .first()
                    .filter(|_| theme.point_count > 0)
                    .map(|point| {
                        (
                            crate::chrome::backdrop::core_color_to_rgba(point.color),
                            theme.opacity,
                        )
                    })
            })
        };
        let control_accent = system
            .accent
            .filter(|_| prefs.flags.has(AppearanceFlag::WindowsAccent))
            .or_else(|| {
                (presented.accent.a() != 0)
                    .then(|| crate::chrome::backdrop::core_color_to_rgba(presented.accent))
            });
        let look = settings.look();
        let (spacing, radii) = chrome_sizes(look);
        Self(ThemeInputs {
            look: theme_look(look),
            appearance,
            system,
            customization: customization_of(prefs),
            typography: interface_typography(settings.interface_font(), theme_look(look), cx),
            spacing,
            radii,
            workspace_surface: workspace,
            native_window_material: !system.high_contrast && presented.material.kind.is_native(),
            control_accent,
        })
    }

    pub(crate) fn theme(&self) -> Theme {
        Theme::build(self.0.clone())
    }
}

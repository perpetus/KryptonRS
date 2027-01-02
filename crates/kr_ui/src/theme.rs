//! Global KryptonRS theme state: light/dark palettes, surface palettes, radii,
//! spacing, typography, motion policy, appearance customization, and system
//! high-contrast / accent overrides.

use std::time::Duration;

use gpui::{App, Global, Pixels, Rgba, WindowAppearance, px};

use crate::assets::IconPack;
use crate::color::{accent_ink, icon_accent, mix};
use crate::glass::Glass;
use crate::icon::IconAccents;
use crate::look::{Corners, Look, LookColors, LookSizes, LookStyle, TextSizes};
use crate::palette::{ChromeInk, Palette, SystemColors};
use crate::tokens::{
    chrome::{Radii, Spacing},
    menus::{MenuDensity, MenuDensityMetrics, MenuPalette},
    motion::{MotionSpeed, MotionTokens, ReduceMotion, scaled_duration},
    search::{OVERLAY, SearchPalette, VoiceGlowThemePalette},
    settings::{
        APPEARANCE_CONTROLS, OnboardingPalette, QuickWindowPalette, SETTINGS, SettingsPalette,
    },
    tooltip::TooltipPalette,
    workspace::{BoostPalette, EditorPalette, THEME},
};
use crate::typography::Typography;

/// The text sizes that Krypton's chrome and Settings tokens are written in.
const CHROME_TEXT: TextSizes = TextSizes {
    body: px(14.0),
    small: px(12.0),
};
const SETTINGS_TEXT: TextSizes = TextSizes {
    body: SETTINGS.body_size,
    small: SETTINGS.description_size,
};

/// What the accent needs against a card. The colors of most themes are far
/// above it and stay as they are.
const MINIMUM_ACCENT_CONTRAST: f32 = 1.9;

/// Light or dark: which palette family the theme uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl From<WindowAppearance> for Appearance {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// User-selected corner roundness profile (`CornerStyle` in KryptonUI).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CornerStyle {
    Square,
    Subtle,
    #[default]
    Rounded,
    Round,
}

impl CornerStyle {
    /// Scales a base radius token, matching `ResolveRadius` in
    /// `presentation/appearance_controls.cpp`.
    #[must_use]
    pub fn resolve(self, radius: Pixels) -> Pixels {
        let value: f32 = radius.into();
        let factor = match self {
            Self::Square => APPEARANCE_CONTROLS.square_radius_scale,
            Self::Subtle => APPEARANCE_CONTROLS.subtle_radius_scale,
            Self::Rounded => 1.0,
            Self::Round => APPEARANCE_CONTROLS.round_radius_scale,
        };
        px(value * factor)
    }
}

/// User-selected chrome row height density (`RowHeight` in KryptonUI).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowHeight {
    Compact,
    #[default]
    Regular,
    Spacious,
}

impl RowHeight {
    /// Adjusts a base row height token, matching `ResolveRowHeight` in
    /// `presentation/appearance_controls.cpp`.
    #[must_use]
    pub fn resolve(self, height: Pixels) -> Pixels {
        match self {
            Self::Compact => height + APPEARANCE_CONTROLS.compact_row_delta,
            Self::Regular => height,
            Self::Spacious => height + APPEARANCE_CONTROLS.spacious_row_delta,
        }
    }
}

/// User appearance customization knobs applied across all views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppearanceSettings {
    pub corners: CornerStyle,
    pub rows: RowHeight,
    pub menu_density: MenuDensity,
    pub motion_speed: MotionSpeed,
    pub reduce_motion: ReduceMotion,
    pub show_shadows: bool,
    pub icon_pack: IconPack,
    pub two_tone_icons: bool,
    pub font_size: Option<u32>,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            corners: CornerStyle::Rounded,
            rows: RowHeight::Regular,
            menu_density: MenuDensity::Compact,
            motion_speed: MotionSpeed::Standard,
            reduce_motion: ReduceMotion::System,
            show_shadows: true,
            icon_pack: IconPack::Fluent,
            two_tone_icons: true,
            font_size: None,
        }
    }
}

/// What a theme is resolved from. A rebuild that changes one input keeps the
/// others.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeInputs {
    pub look: Look,
    pub appearance: Appearance,
    pub system: SystemColors,
    pub customization: AppearanceSettings,
    pub typography: Typography,
    /// Sizes that the shell's layout maths shares.
    pub spacing: Spacing,
    pub radii: Radii,
    /// Active workspace accent and opacity.
    pub workspace_surface: Option<(Rgba, f32)>,
    /// Whether the window shows a native material (`IsNativeWindowMaterial`).
    pub native_window_material: bool,
    pub glass: Glass,
    pub control_accent: Option<Rgba>,
}

impl ThemeInputs {
    /// Krypton's defaults in `appearance`.
    #[must_use]
    pub fn new(appearance: Appearance) -> Self {
        Self {
            look: Look::default(),
            appearance,
            system: SystemColors::default(),
            customization: AppearanceSettings::default(),
            typography: Typography::krypton(),
            spacing: Spacing::KRYPTON,
            radii: Radii::KRYPTON,
            workspace_surface: None,
            native_window_material: false,
            glass: Glass::Off,
            control_accent: None,
        }
    }

    /// Draws with `look`, in its own spacing and corners.
    #[must_use]
    pub fn with_look(mut self, look: Look) -> Self {
        self.look = look;
        (self.spacing, self.radii) = look
            .style()
            .map_or((Spacing::KRYPTON, Radii::KRYPTON), |style| {
                (style.spacing, style.corners.radii())
            });
        self
    }
}

/// Every colour, font, radius, spacing, and motion policy a view draws with.
/// Read it with [`ActiveTheme::theme`]; never hardcode design values in views.
#[derive(Clone, Debug)]
pub struct Theme {
    pub look: Look,
    pub appearance: Appearance,
    pub system: SystemColors,
    pub accent: Rgba,
    pub palette: Palette,
    pub chrome_ink: ChromeInk,
    pub icon_accents: IconAccents,
    pub menu: MenuPalette,
    pub search: SearchPalette,
    pub search_selected: Rgba,
    pub settings: SettingsPalette,
    pub tooltip: TooltipPalette,
    pub editor: EditorPalette,
    pub boost: BoostPalette,
    pub onboarding: OnboardingPalette,
    pub quick_window: QuickWindowPalette,
    pub voice_glow: VoiceGlowThemePalette,
    pub typography: Typography,
    pub radii: Radii,
    pub spacing: Spacing,
    /// Menu, app-menu and Settings geometry.
    pub sizes: LookSizes,
    pub motion: MotionTokens,
    pub customization: AppearanceSettings,
    /// Active workspace accent and opacity, kept across rebuilds.
    pub workspace_surface: Option<(Rgba, f32)>,
    /// Whether the window shows a native material (`IsNativeWindowMaterial`).
    pub native_window_material: bool,
    /// The glass that popups and controls show.
    pub glass: Glass,
    control_accent: Option<Rgba>,
}

impl Global for Theme {}

impl Theme {
    /// Builds a full theme for `appearance` with default Krypton customization.
    #[must_use]
    pub fn new(appearance: Appearance) -> Self {
        Self::build(ThemeInputs::new(appearance))
    }

    fn into_inputs(self) -> ThemeInputs {
        ThemeInputs {
            look: self.look,
            appearance: self.appearance,
            system: self.system,
            customization: self.customization,
            typography: self.typography,
            spacing: self.spacing,
            radii: self.radii,
            workspace_surface: self.workspace_surface,
            native_window_material: self.native_window_material,
            glass: self.glass,
            control_accent: self.control_accent,
        }
    }

    /// Rebuilds the theme with updated [`Appearance`] (light or dark),
    /// preserving platform system colours, customization, typography, and the
    /// workspace surface.
    #[must_use]
    pub fn with_appearance(self, appearance: Appearance) -> Self {
        Self::build(ThemeInputs {
            appearance,
            ..self.into_inputs()
        })
    }

    /// Rebuilds the theme with updated platform [`SystemColors`] (high contrast
    /// and Windows accent colour), preserving customization, typography, and
    /// the workspace surface.
    #[must_use]
    pub fn with_system_colors(self, system: SystemColors) -> Self {
        Self::build(ThemeInputs {
            system,
            ..self.into_inputs()
        })
    }

    /// Rebuilds the theme with a workspace accent/opacity override and optional
    /// native window material flag (`IsNativeWindowMaterial`).
    #[must_use]
    pub fn with_workspace_surface(
        self,
        workspace_surface: Option<(Rgba, f32)>,
        native_window_material: bool,
    ) -> Self {
        Self::build(ThemeInputs {
            workspace_surface,
            native_window_material,
            ..self.into_inputs()
        })
    }

    /// Rebuilds the theme with updated [`AppearanceSettings`].
    #[must_use]
    pub fn with_customization(self, customization: AppearanceSettings) -> Self {
        Self::build(ThemeInputs {
            customization,
            ..self.into_inputs()
        })
    }

    /// Rebuilds the theme in another desktop's [`Look`].
    #[must_use]
    pub fn with_look(self, look: Look) -> Self {
        Self::build(self.into_inputs().with_look(look))
    }

    /// Resolves a window theme from its host, workspace and platform inputs.
    #[must_use]
    pub fn build(inputs: ThemeInputs) -> Self {
        let ThemeInputs {
            look,
            appearance,
            system,
            customization,
            typography,
            spacing,
            radii,
            workspace_surface,
            native_window_material,
            glass,
            control_accent,
        } = inputs;
        let style = look.style();
        let accent = control_accent
            .or_else(|| workspace_surface.map(|(color, _)| color))
            .or(system.accent)
            .unwrap_or_else(|| style.map_or(THEME.default_accent, |style| style.accent));

        let colors = style.map(|style| style.colors(appearance));
        let base_palette = colors.map_or_else(
            || match appearance {
                Appearance::Light => Palette::light(),
                Appearance::Dark => Palette::dark(),
            },
            |colors| colors.chrome,
        );
        let palette = if system.high_contrast {
            base_palette.with_high_contrast(system)
        } else {
            base_palette
        };
        // Buttons, switches and marks in the accent have to stand out. A nearly
        // black one on a dark card, or a nearly white one on a light card,
        // moves as far as that takes.
        let accent = if system.high_contrast || style.is_some() {
            accent
        } else {
            icon_accent(accent, &[palette.overlay], MINIMUM_ACCENT_CONTRAST).unwrap_or(accent)
        };

        let chrome_ink = if system.high_contrast {
            ChromeInk::from_palette(&palette)
        } else if native_window_material {
            ChromeInk::for_native_material(&palette)
        } else if let (Appearance::Light, Some((primary, opacity))) =
            (appearance, workspace_surface)
        {
            ChromeInk::for_light_workspace(opacity, primary)
        } else {
            ChromeInk::from_palette(&palette)
        };

        let (
            mut menu,
            mut search,
            mut settings,
            mut tooltip,
            mut editor,
            boost,
            onboarding,
            quick_window,
            voice_glow,
        ) = match appearance {
            Appearance::Light => (
                MenuPalette::LIGHT,
                SearchPalette::LIGHT,
                SettingsPalette::LIGHT,
                TooltipPalette::LIGHT,
                EditorPalette::LIGHT,
                BoostPalette::LIGHT,
                OnboardingPalette::LIGHT,
                QuickWindowPalette::LIGHT,
                VoiceGlowThemePalette::LIGHT,
            ),
            Appearance::Dark => (
                MenuPalette::DARK,
                SearchPalette::DARK,
                SettingsPalette::DARK,
                TooltipPalette::DARK,
                EditorPalette::DARK,
                BoostPalette::DARK,
                OnboardingPalette::DARK,
                QuickWindowPalette::DARK,
                VoiceGlowThemePalette::DARK,
            ),
        };

        if let Some(colors) = colors {
            menu = colors.menu;
            search = colors.search;
            settings = colors.settings;
            tooltip = colors.tooltip;
        }

        let search_selected = if system.high_contrast {
            palette.tab_active
        } else {
            let transparent_accent = Rgba { a: 0.0, ..accent };
            let opacity = style.map_or(OVERLAY.selection_opacity, |style| style.selection_opacity);
            mix(transparent_accent, accent, opacity)
        };

        if system.high_contrast {
            menu = MenuPalette {
                background: palette.pill,
                border: palette.text,
                separator: palette.text,
            };
            search = SearchPalette {
                background: palette.pill,
                border: palette.text,
                input: palette.text,
                text: palette.text,
                description: palette.text,
                url: palette.text,
                hover: palette.tab_active,
                selected_text: palette.text,
            };
            settings = SettingsPalette {
                background: palette.pill,
                border: palette.text,
                surface: palette.pill,
                foreground: palette.text,
                secondary: palette.text,
            };
            tooltip = TooltipPalette {
                background: palette.pill,
                border: palette.text,
                text: palette.text,
            };
            editor = EditorPalette {
                controls_card_top: palette.pill,
                controls_card_bottom: palette.pill,
                controls_card_border: palette.text,
                opacity_track: palette.pill,
                board: palette.pill,
                dots: palette.text,
                foreground: palette.text,
                hover: palette.tab_active,
                selection: palette.tab_active,
                dial_dots: palette.text,
                dial_handler: palette.text,
                wave: palette.text,
                wave_muted: palette.text,
                thumb: palette.text,
                point_border: palette.text,
            };
        }

        let chrome_floor = workspace_surface.map_or(palette.page_background, |(color, _)| color);
        let icon_accents = IconAccents::compute(
            accent,
            chrome_floor,
            menu.background,
            &palette,
            customization.two_tone_icons,
            system.high_contrast,
        );

        Self {
            look,
            appearance,
            system,
            accent,
            palette,
            chrome_ink,
            icon_accents,
            menu,
            search,
            search_selected,
            settings,
            tooltip,
            editor,
            boost,
            onboarding,
            quick_window,
            voice_glow,
            typography,
            radii,
            spacing,
            sizes: style.map_or(LookSizes::KRYPTON, |style| style.sizes),
            motion: MotionTokens::KRYPTON,
            customization,
            workspace_surface,
            native_window_material,
            glass,
            control_accent,
        }
    }

    /// Resolves a base radius token through the active [`CornerStyle`].
    #[must_use]
    pub fn resolve_radius(&self, radius: Pixels) -> Pixels {
        self.customization.corners.resolve(radius)
    }

    /// Resolves a base row height through the active [`RowHeight`] density.
    #[must_use]
    pub fn resolve_row_height(&self, height: Pixels) -> Pixels {
        self.customization.rows.resolve(height)
    }

    /// A corner in the look, or `krypton` in Krypton's, through the Corners
    /// setting.
    #[must_use]
    pub fn corner(&self, of: impl FnOnce(&Corners) -> Pixels, krypton: Pixels) -> Pixels {
        self.resolve_radius(
            self.look
                .style()
                .map_or(krypton, |style| of(&style.corners)),
        )
    }

    /// A value of the look, or `krypton` in Krypton's.
    pub fn pick<T>(&self, of: impl FnOnce(&LookStyle) -> T, krypton: T) -> T {
        self.look.style().map_or(krypton, of)
    }

    /// The look's own colours. High contrast uses the system's, as in
    /// Krypton's look.
    #[must_use]
    pub fn look_colors(&self) -> Option<&'static LookColors> {
        self.look
            .style()
            .filter(|_| !self.system.high_contrast)
            .map(|style| style.colors(self.appearance))
    }

    /// A colour of the look, or `krypton` in Krypton's and in high contrast.
    pub fn paint(&self, of: impl FnOnce(&LookColors) -> Rgba, krypton: Rgba) -> Rgba {
        self.look_colors().map_or(krypton, of)
    }

    /// Text and icons on the accent, in a look of its own.
    #[must_use]
    pub fn accent_ink(&self) -> Rgba {
        accent_ink(self.accent)
    }

    /// Row geometry of menus in the user's density.
    #[must_use]
    pub fn menu_metrics(&self) -> MenuDensityMetrics {
        self.menu_metrics_at(self.customization.menu_density)
    }

    #[must_use]
    pub fn menu_metrics_at(&self, density: MenuDensity) -> MenuDensityMetrics {
        self.look
            .style()
            .map_or_else(|| density.metrics(), |style| style.menu_row(density))
    }

    /// Scales a text size of the window's chrome to the look and the
    /// interface font-size override.
    #[must_use]
    pub fn scale_font(&self, size: Pixels) -> Pixels {
        self.scale_font_from(size, CHROME_TEXT)
    }

    /// Scales a text size of Settings, whose body text is larger than the
    /// chrome's.
    #[must_use]
    pub fn settings_font(&self, size: Pixels) -> Pixels {
        self.scale_font_from(size, SETTINGS_TEXT)
    }

    fn scale_font_from(&self, size: Pixels, from: TextSizes) -> Pixels {
        let size = self
            .look
            .style()
            .map_or(size, |style| style.text.map(size, from));
        Typography::scale_size(size, self.customization.font_size)
    }

    /// Returns whether animations should play, matching `NativeMotion::Enabled`
    /// in `native_motion.cpp:78-84`.
    #[must_use]
    pub fn animations_enabled(&self, cx: &App) -> bool {
        if !self.motion.enabled || self.system.high_contrast {
            return false;
        }
        match self.customization.reduce_motion {
            ReduceMotion::Never => true,
            ReduceMotion::Always => false,
            ReduceMotion::System => !cx.reduce_motion(),
        }
    }

    /// Scales a millisecond duration by the active [`MotionSpeed`].
    #[must_use]
    pub fn duration(&self, ms: f32) -> Duration {
        scaled_duration(ms, self.customization.motion_speed)
    }
}

/// Reads the active theme from any context.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        crate::theme_for_window(self.window_context_entity(), self)
    }
}

/// Installs the theme global. Call once, before opening a window.
pub fn init(appearance: Appearance, cx: &mut App) {
    crate::symbol_font::register(cx);
    crate::wheel_glide::register(cx);
    cx.set_global(Theme::new(appearance));
}

/// Pushes updated [`Appearance`] (light or dark) into the active [`Theme`]
/// global and notifies every open window if it changed.
pub fn update_appearance(appearance: Appearance, cx: &mut App) {
    let Some(current) = cx.try_global::<Theme>() else {
        return;
    };
    if current.appearance == appearance {
        return;
    }
    let next = current.clone().with_appearance(appearance);
    cx.set_global(next);
    cx.refresh_windows();
}

/// Pushes updated platform [`SystemColors`] into the active [`Theme`] global
/// and notifies every open window if anything changed.
pub fn update_system_colors(system: SystemColors, cx: &mut App) {
    let Some(current) = cx.try_global::<Theme>() else {
        return;
    };
    if current.system == system {
        return;
    }
    let next = current.clone().with_system_colors(system);
    cx.set_global(next);
    cx.refresh_windows();
}

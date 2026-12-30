//! Workspace accents, background colors and window material selection.

use crate::core::{
    color::{Color, mix},
    geometry::{Point, Rect},
};
use crate::metrics::theme as tokens;
use crate::model::{
    appearance::{AppearanceFlag, AppearancePrefs, IconPack, MenuMaterialKind, WindowMaterialKind},
    appearance_controls::AppearanceControls,
    glass::wants_live_glass,
    window::WindowFlag,
    workspace_theme::WorkspaceTheme,
};
use crate::presentation::theme_gradient::{
    ThemeGradient, sample_theme_gradient, workspace_theme_gradient,
};
use crate::state::{window::WindowChromeState, workspaces::WorkspacesState};

/// Material that the window can currently render and the selected tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowMaterial {
    pub kind: WindowMaterialKind,
    pub tint: Color,
}

/// Current window and workspace appearance for shared controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePresentation<'a> {
    pub menu_material: MenuMaterialKind,
    pub icon_pack: IconPack,
    pub incognito: bool,
    pub workspace: Option<&'a WorkspaceTheme>,
    pub workspace_gradient: Option<ThemeGradient>,
    pub dark: bool,
    pub high_contrast: bool,
    pub show_shadows: bool,
    pub two_tone_icons: bool,
    pub material: WindowMaterial,
    pub gradient_start: Color,
    pub gradient_end: Color,
    pub accent: Color,
    pub customization: AppearanceControls,
}

/// Resolve the selected workspace color and active draft, keeping incognito
/// and high contrast on the neutral background.
#[must_use]
pub fn present_theme<'a>(
    chrome: &WindowChromeState,
    prefs: &AppearancePrefs,
    workspaces: &WorkspacesState,
    workspace: Option<&'a WorkspaceTheme>,
) -> ThemePresentation<'a> {
    let theme = chrome.theme;
    let base = tokens::gradient_base(theme.dark);
    let mut accent = workspaces
        .active()
        .and_then(|id| workspaces.find(id))
        .map_or(theme.accent, |space| space.color);
    let neutral = theme.incognito || theme.high_contrast || !theme.dark || accent.a() == 0;
    let workspace =
        workspace.filter(|value| value.customized && !theme.incognito && !theme.high_contrast);
    let primary = workspace
        .filter(|value| value.point_count > 0)
        .map(|value| value.points[0].color);
    if let Some(primary) = primary {
        accent = primary;
    }
    let material = present_window_material(chrome, prefs, base, primary);
    let workspace_gradient = workspace.map(|value| workspace_theme_gradient(value, theme.dark));
    let (gradient_start, gradient_end) = if let Some(gradient) = &workspace_gradient {
        let unit = Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        (
            sample_theme_gradient(gradient, unit, Point { x: 0.0, y: 0.0 }),
            sample_theme_gradient(gradient, unit, Point { x: 1.0, y: 1.0 }),
        )
    } else if neutral {
        (base, base)
    } else {
        (
            mix(base, accent, tokens::GRADIENT_MIX_TOP),
            mix(base, accent, tokens::GRADIENT_MIX_BOTTOM),
        )
    };
    ThemePresentation {
        menu_material: present_menu_material(chrome, prefs),
        icon_pack: prefs.icon_pack,
        incognito: theme.incognito,
        workspace,
        workspace_gradient,
        dark: theme.dark,
        high_contrast: theme.high_contrast,
        show_shadows: !prefs.flags.has(AppearanceFlag::HideShadows),
        two_tone_icons: !prefs.flags.has(AppearanceFlag::MonochromeIcons),
        material,
        gradient_start,
        gradient_end,
        accent,
        customization: prefs.customization,
    }
}

/// Glass needs something to look through, so a solid menu gets acrylic
/// beneath its glass.
const fn present_menu_material(
    chrome: &WindowChromeState,
    prefs: &AppearancePrefs,
) -> MenuMaterialKind {
    let glass = wants_live_glass(prefs.glass_mode)
        && chrome.window_transparency
        && !chrome.theme.high_contrast;
    if glass && matches!(prefs.menu_material, MenuMaterialKind::Solid) {
        MenuMaterialKind::Acrylic
    } else {
        prefs.menu_material
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded material opacity to a byte"
)]
fn present_window_material(
    chrome: &WindowChromeState,
    prefs: &AppearancePrefs,
    base: Color,
    primary: Option<Color>,
) -> WindowMaterial {
    let selected = prefs.window_material;
    let flags = chrome.window.flags;
    let native = selected.is_native()
        && chrome.window_transparency
        && !chrome.theme.high_contrast
        && !flags.has(WindowFlag::Fullscreen)
        && !flags.has(WindowFlag::TabFullscreen)
        && !flags.has(WindowFlag::Quick);
    let kind = if native {
        selected
    } else {
        WindowMaterialKind::Solid
    };
    let mut tint = if selected.is_native()
        && let Some(primary) = primary.filter(|color| color.a() != 0)
    {
        let opacity = match selected {
            WindowMaterialKind::Mica => tokens::MICA_OPACITY,
            WindowMaterialKind::MicaAlt => tokens::MICA_ALT_OPACITY,
            WindowMaterialKind::Acrylic => tokens::ACRYLIC_OPACITY,
            WindowMaterialKind::Solid => 0.0,
        };
        mix(base, primary, tokens::WINDOW_COLOR_MIX).with_alpha((opacity * 255.0).round() as u8)
    } else {
        Color::default()
    };
    if kind == WindowMaterialKind::Acrylic && prefs.customization.opacity != 0 {
        let base_tint = if tint.a() == 0 { base } else { tint };
        let alpha = (f64::from(prefs.customization.opacity) * 255.0 / 100.0).round() as u8;
        tint = base_tint.with_alpha(alpha);
    }
    WindowMaterial { kind, tint }
}

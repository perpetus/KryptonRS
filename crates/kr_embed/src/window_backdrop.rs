//! Window background, theme and backdrop sent to the host after each
//! publication (`shell.cpp:1251-1298`, `browser_backdrop_port.cpp`).
//!
//! The host paints the window frame, the page corners and the split outline
//! from these values, so without them nothing is drawn behind the chrome.

use std::{cell::RefCell, mem::size_of, ptr::null};

use gpui::{App, Entity, Rgba};
use kr_abi_types::{
    KrGradientKind_KR_GRADIENT_DIAGONAL, KrGradientKind_KR_GRADIENT_LINEAR,
    KrGradientKind_KR_GRADIENT_RADIAL, KrGradientLayer, KrImage, KrThemePoint, KrWindowBackdrop,
    KrWindowBackdropFlags_KR_WINDOW_BACKDROP_NATIVE_MATERIAL,
    KrWindowBackdropFlags_KR_WINDOW_BACKDROP_TRANSPARENT, KrWorkspaceTheme,
    KrWorkspaceThemeFlags_KR_THEME_CUSTOMIZED,
};
use kr_core::{
    core::{
        color::{Color, mix},
        ids::SpaceId,
    },
    model::{
        appearance::WindowMaterialKind,
        glass::glass_transparent_chrome,
        workspace_theme::{MAX_THEME_POINTS, WorkspaceTheme},
    },
    presentation::{
        multi_page::{GlanceButtonTheme, glance_button_colors, split_outline_color},
        theme::present_theme,
        theme_gradient::{GradientKind, GradientLayer, make_workspace_gradient},
    },
};
use kr_shell::{ShellSession, browser_window_radius, theme_look};
use kr_ui::{Appearance, assets::grain_pixels_bgra, color::rgba_to_u8};

use crate::browser_abi::BrowserCallbacks;

const EMPTY_LAYER: KrGradientLayer = KrGradientLayer {
    struct_size: size_of::<KrGradientLayer>(),
    kind: 0,
    color: 0,
    angle: 0.0,
    center_x: 0.0,
    start: 0.0,
    end: 0.0,
};

/// Values last sent to the host, compared on each publication so the host is
/// called only when one changes.
#[derive(Default)]
pub(super) struct WindowBackdropCache {
    background: Option<(Color, Color)>,
    theme: Option<(WorkspaceTheme, Option<SpaceId>, bool)>,
    pane_outline: Option<Color>,
    glance: Option<[Color; 5]>,
    transparent_chrome: Option<bool>,
    material: Option<(WindowMaterialKind, Color)>,
    corner_radius: Option<f32>,
}

/// The host calls one publication needs.
#[derive(Clone, Copy, Default)]
struct Sends {
    background: bool,
    theme: bool,
    backdrop: bool,
}

impl WindowBackdropCache {
    fn update(&mut self, appearance: &WindowAppearance) -> Sends {
        let mut sends = Sends::default();
        let background = (appearance.gradient_start, appearance.gradient_end);
        if self.background != Some(background) {
            self.background = Some(background);
            sends.background = true;
            sends.backdrop = true;
        }
        let theme = appearance.workspace.clone().unwrap_or_default();
        let changed = self.theme.as_ref().is_none_or(|(last, space, dark)| {
            *last != theme || *space != appearance.space || *dark != appearance.dark
        });
        if changed {
            self.theme = Some((theme, appearance.space, appearance.dark));
            sends.theme = true;
            sends.backdrop = true;
        }
        // High contrast keeps a neutral gradient while the accent that
        // outlines a split's focused page can still change.
        sends.backdrop |= replace(&mut self.pane_outline, appearance.pane_outline);
        sends.backdrop |= replace(&mut self.glance, appearance.glance);
        sends.backdrop |= replace(&mut self.transparent_chrome, appearance.transparent_chrome);
        sends.backdrop |= replace(
            &mut self.material,
            (appearance.material, appearance.material_tint),
        );
        sends.backdrop |= replace(&mut self.corner_radius, appearance.corner_radius);
        sends
    }
}

/// Stores `value` and reports whether it differs from the previous one.
fn replace<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    if slot.as_ref() == Some(&value) {
        return false;
    }
    *slot = Some(value);
    true
}

/// Owned appearance inputs, read before any host call so no session borrow
/// is held across one.
struct WindowAppearance {
    space: Option<SpaceId>,
    /// The customized workspace theme the window follows, if any.
    workspace: Option<WorkspaceTheme>,
    gradient_start: Color,
    gradient_end: Color,
    dark: bool,
    high_contrast: bool,
    pane_outline: Color,
    glance: [Color; 5],
    transparent_chrome: bool,
    material: WindowMaterialKind,
    material_tint: Color,
    /// Of the window's own corners. Zero where the system rounds them.
    corner_radius: f32,
}

impl WindowAppearance {
    fn read(session: &ShellSession, cx: &App) -> Self {
        let store = session.store();
        let prefs = store.settings().appearance();
        // Glass is always off (`SettingsState` forces it), so the customized
        // workspace is the one `present_theme` keeps.
        let theme = present_theme(
            store.window(),
            prefs,
            store.workspaces(),
            session.active_workspace_theme(),
        );
        let appearance = if theme.dark {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        let palette = theme_look(store.settings().look()).palette(appearance);
        // Beside the page the host paints what `ShellSession::space_gradient`
        // paints behind the chrome, which starts from the look's own base.
        let (gradient_start, gradient_end) =
            if theme.workspace_gradient.is_some() || theme.high_contrast {
                (theme.gradient_start, theme.gradient_end)
            } else {
                let base = token_color(palette.gradient_base);
                let tinted = |weight| {
                    if theme.dark && !theme.incognito && theme.accent.a() != 0 {
                        mix(base, theme.accent, weight)
                    } else {
                        base
                    }
                };
                (
                    tinted(palette.gradient_mix_top),
                    tinted(palette.gradient_mix_bottom),
                )
            };
        let glance = glance_button_colors(GlanceButtonTheme {
            accent: theme.accent,
            text: token_color(palette.text),
            overlay: token_color(palette.overlay),
            selection: token_color(palette.selection),
            dark: theme.dark,
            high_contrast: theme.high_contrast,
            show_shadows: theme.show_shadows,
        });
        Self {
            space: store.workspaces().active(),
            workspace: theme.workspace.cloned(),
            gradient_start,
            gradient_end,
            dark: theme.dark,
            high_contrast: theme.high_contrast,
            pane_outline: split_outline_color(theme.accent, theme.dark),
            glance: [
                glance.button,
                glance.button_hover,
                glance.button_icon,
                glance.shadow,
                glance.button_shadow,
            ],
            transparent_chrome: glass_transparent_chrome(prefs.glass_mode) && !theme.high_contrast,
            material: theme.material.kind,
            material_tint: theme.material.tint,
            corner_radius: browser_window_radius(session.resolved_theme(cx)).into(),
        }
    }

    fn theme_contract(&self) -> KrWorkspaceTheme {
        let theme = self.workspace.clone().unwrap_or_default();
        KrWorkspaceTheme {
            struct_size: size_of::<KrWorkspaceTheme>(),
            space: self.space.map_or(0, SpaceId::get),
            flags: if theme.customized {
                KrWorkspaceThemeFlags_KR_THEME_CUSTOMIZED.cast_unsigned()
            } else {
                0
            },
            scheme: theme.scheme as u32,
            harmony: theme.harmony as u32,
            mode: theme.mode as u32,
            point_count: u32::try_from(theme.point_count).unwrap_or(u32::MAX),
            opacity: theme.opacity,
            texture: theme.texture,
            lightness: theme.lightness,
            points: theme.points.map(|point| KrThemePoint {
                x: point.position.x,
                y: point.position.y,
                color: point.color.0,
            }),
        }
    }

    fn send_backdrop(&self, host: &BrowserCallbacks, cx: &mut App) {
        let workspace = self.workspace.as_ref();
        let mut colors = [Color::default(); MAX_THEME_POINTS];
        let mut count = 0;
        if let Some(theme) = workspace.filter(|_| !self.high_contrast) {
            for (slot, point) in colors.iter_mut().zip(&theme.points).take(theme.point_count) {
                *slot = point.color;
                count += 1;
            }
        }
        let gradient = make_workspace_gradient(
            colors.get(..count).unwrap_or_default(),
            workspace.map_or(0.0, |theme| theme.opacity),
            self.dark,
        );
        let mut layers = [EMPTY_LAYER; MAX_THEME_POINTS];
        for (slot, layer) in layers.iter_mut().zip(gradient.layers()) {
            *slot = gradient_layer(layer);
        }
        let mut base = gradient.base;
        let mut layer_count = gradient.layers().len();
        if workspace.is_none() {
            base = self.gradient_end;
            if self.gradient_start != self.gradient_end
                && let Some(first) = layers.first_mut()
            {
                layer_count = 1;
                *first = KrGradientLayer {
                    kind: KrGradientKind_KR_GRADIENT_DIAGONAL.cast_unsigned(),
                    color: self.gradient_start.0,
                    end: 1.0,
                    ..EMPTY_LAYER
                };
            }
        }
        let texture = match workspace {
            Some(theme) if theme.customized && !self.high_contrast => theme.texture,
            _ => 0.0,
        };
        let grain = if texture > 0.0 {
            let (pixels, width, height) = grain_pixels_bgra();
            KrImage {
                struct_size: size_of::<KrImage>(),
                id: 0,
                width: width.cast_signed(),
                height: height.cast_signed(),
                stride: width.saturating_mul(4).cast_signed(),
                pixels: pixels.as_ptr(),
            }
        } else {
            KrImage {
                struct_size: 0,
                id: 0,
                width: 0,
                height: 0,
                stride: 0,
                pixels: null(),
            }
        };
        let native = self.material.is_native();
        let mut flags = 0;
        if self.transparent_chrome || native {
            flags |= KrWindowBackdropFlags_KR_WINDOW_BACKDROP_TRANSPARENT.cast_unsigned();
        }
        if native {
            flags |= KrWindowBackdropFlags_KR_WINDOW_BACKDROP_NATIVE_MATERIAL.cast_unsigned();
        }
        let [button, button_hover, button_icon, shadow, button_shadow] = self.glance;
        let backdrop = KrWindowBackdrop {
            struct_size: size_of::<KrWindowBackdrop>(),
            base: base.0,
            layer_count,
            layers: layers.as_ptr(),
            layer_size: size_of::<KrGradientLayer>(),
            texture,
            grain,
            pane_outline: self.pane_outline.0,
            glance_button: button.0,
            glance_button_hover: button_hover.0,
            glance_button_icon: button_icon.0,
            glance_shadow: shadow.0,
            glance_button_shadow: button_shadow.0,
            flags,
            reserved_window_material: 0,
            window_material_tint: if native { self.material_tint.0 } else { 0 },
            reserved_window_corner: 0,
            window_corner_radius: self.corner_radius,
        };
        host.set_window_backdrop(cx, &backdrop);
    }
}

fn gradient_layer(layer: &GradientLayer) -> KrGradientLayer {
    let (kind, angle, center_x) = match layer.kind {
        GradientKind::Linear { angle } => (KrGradientKind_KR_GRADIENT_LINEAR, angle, 0.0),
        GradientKind::Radial { center_x } => (KrGradientKind_KR_GRADIENT_RADIAL, 0.0, center_x),
    };
    KrGradientLayer {
        struct_size: size_of::<KrGradientLayer>(),
        kind: kind.cast_unsigned(),
        color: layer.color.0,
        angle,
        center_x,
        start: layer.start,
        end: layer.end,
    }
}

/// A design-token colour as packed ARGB.
fn token_color(color: Rgba) -> Color {
    let [r, g, b, a] = rgba_to_u8(color);
    Color(u32::from_be_bytes([a, r, g, b]))
}

/// Sends the window background, theme and backdrop that changed since the
/// last publication, in the source's order.
pub(super) fn publish(
    host: &BrowserCallbacks,
    cache: &RefCell<WindowBackdropCache>,
    session: &Entity<ShellSession>,
    cx: &mut App,
) {
    let appearance = WindowAppearance::read(session.read(cx), cx);
    let sends = cache.borrow_mut().update(&appearance);
    if sends.background {
        host.set_window_background(cx, appearance.gradient_start.0, appearance.gradient_end.0);
    }
    if sends.theme {
        host.set_window_theme(cx, &appearance.theme_contract(), appearance.dark);
    }
    if sends.backdrop && host.can_set_window_backdrop() {
        appearance.send_backdrop(host, cx);
    }
}

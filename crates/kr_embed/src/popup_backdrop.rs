//! WinAppSDK popup backdrop installation for embedded browser shells.

use std::sync::Arc;

use gpui::App;
use kr_core::model::appearance::MenuMaterialKind;
use kr_platform_win::{
    SystemThemeMode, init_system_theme_with_mode,
    winappsdk::{
        BackdropMaterial, BackdropSurface, PopupBackdropConfig, PopupContentRect,
        attach_popup_backdrop, sync_open_backdrops, warm_up_if_needed,
    },
};
use kr_shell::{PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec};

const fn appearance_for_host(dark: bool) -> kr_ui::Appearance {
    if dark {
        kr_ui::Appearance::Dark
    } else {
        kr_ui::Appearance::Light
    }
}

/// Installs theme globals using the host's initial `dark` appearance, registers
/// the system theme listener in `HostOwnsAppearance` mode (keeping Windows high
/// contrast, accent, disabled text, motion preference, and WinAppSDK backdrops
/// while never overwriting host appearance), and installs the popup backdrop
/// factory on `kr_shell`.
pub(super) fn install(host_dark: bool, cx: &mut App) {
    let appearance = appearance_for_host(host_dark);
    if cx.try_global::<kr_ui::Theme>().is_none() {
        kr_ui::init(appearance, cx);
        init_system_theme_with_mode(SystemThemeMode::HostOwnsAppearance, cx);
    } else {
        kr_ui::update_appearance(appearance, cx);
        sync_open_backdrops(cx);
    }
    kr_shell::init_popup_backdrop(
        Arc::new(|window, spec, cx| {
            let surface = attach_popup_backdrop(
                window,
                popup_content_rect(spec.content_rect),
                popup_backdrop_config(spec),
                cx,
            );
            Box::new(EmbedPopupBackdrop(surface))
        }),
        cx,
    );
}

/// Applies host-driven light/dark appearance updates to `kr_ui`'s theme global
/// and refreshes any open WinAppSDK popup backdrops.
pub(super) fn sync_host_appearance(host_dark: bool, cx: &mut App) {
    kr_ui::update_appearance(appearance_for_host(host_dark), cx);
    sync_open_backdrops(cx);
}

/// Schedules off-critical-path WinAppSDK bootstrap and composition warm-up
/// once the first steady chrome frame presents.
pub(super) fn warm_up(material: MenuMaterialKind, cx: &mut App) {
    warm_up_if_needed(backdrop_material(material), cx);
}

struct EmbedPopupBackdrop(BackdropSurface);

impl PopupBackdropHandle for EmbedPopupBackdrop {
    fn set_content_rect(&self, rect: PopupBackdropRectPx, scale_factor: f32) {
        self.0
            .set_content_rect(popup_content_rect(rect), scale_factor);
    }

    fn set_spec(&self, spec: PopupBackdropSpec, cx: &mut App) {
        self.0.set_config(popup_backdrop_config(spec), cx);
    }

    fn set_on_change(&self, callback: Box<dyn Fn(&mut App)>) {
        self.0.set_on_change(move |cx| callback(cx));
    }

    fn expects_backdrop(&self, cx: &App) -> bool {
        self.0.expects_backdrop(cx)
    }
}

const fn popup_content_rect(rect: PopupBackdropRectPx) -> PopupContentRect {
    PopupContentRect {
        x_px: rect.x_px,
        y_px: rect.y_px,
        width_px: rect.width_px,
        height_px: rect.height_px,
    }
}

const fn backdrop_material(material: MenuMaterialKind) -> BackdropMaterial {
    match material {
        MenuMaterialKind::Default | MenuMaterialKind::Acrylic => BackdropMaterial::AcrylicBase,
        MenuMaterialKind::AcrylicThin => BackdropMaterial::AcrylicThin,
        MenuMaterialKind::Mica => BackdropMaterial::MicaBase,
        MenuMaterialKind::Solid => BackdropMaterial::Solid,
    }
}

const fn popup_backdrop_config(spec: PopupBackdropSpec) -> PopupBackdropConfig {
    PopupBackdropConfig {
        material: backdrop_material(spec.material),
        frost: None,
        corner_radius_dip: spec.corner_radius_dip,
        border_thickness_dip: spec.border_thickness_dip,
    }
}

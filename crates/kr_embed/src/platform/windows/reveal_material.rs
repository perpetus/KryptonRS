//! The browser window's material behind chrome that slides over the page.

use std::sync::Arc;

use gpui::{App, CompositorMotion, Rgba};
use kr_core::model::appearance::WindowMaterialKind;
use kr_platform_win::winappsdk::{
    BackdropMaterial, BackdropSurface, BackdropTint, PopupBackdropConfig, PopupContentRect,
    attach_popup_backdrop,
};
use kr_shell::{RevealMaterialHandle, RevealMaterialSpec};

/// Lets slide-out bars bring the window's material along.
pub(super) fn install(cx: &mut App) {
    kr_shell::init_reveal_material(
        Arc::new(|window, spec, cx| {
            let surface = attach_popup_backdrop(window, content_rect(spec), config(spec), cx);
            // Its brush arrives later, in the middle of the bar's slide.
            surface.set_opacity(0.0);
            Box::new(BarMaterial(surface))
        }),
        cx,
    );
}

struct BarMaterial(BackdropSurface);

impl RevealMaterialHandle for BarMaterial {
    fn set_spec(&self, spec: RevealMaterialSpec, cx: &mut App) {
        self.0
            .set_content_rect(content_rect(spec), spec.scale_factor);
        self.0.set_config(config(spec), cx);
    }

    fn set_on_change(&self, callback: Box<dyn Fn(&mut App)>) {
        self.0.set_on_change(move |cx| callback(cx));
    }

    fn shows(&self, cx: &App) -> bool {
        self.0.expects_backdrop(cx)
    }

    fn set_opacity(&self, opacity: f32) {
        self.0.set_opacity(opacity);
    }

    fn play_slide(&self, motion: &CompositorMotion<'_>) -> bool {
        self.0.play_slide(motion)
    }

    fn stop_slide(&self) {
        self.0.stop_slide();
    }
}

const fn content_rect(spec: RevealMaterialSpec) -> PopupContentRect {
    PopupContentRect {
        x_px: spec.rect.x_px,
        y_px: spec.rect.y_px,
        width_px: spec.rect.width_px,
        height_px: spec.rect.height_px,
    }
}

fn config(spec: RevealMaterialSpec) -> PopupBackdropConfig {
    PopupBackdropConfig {
        material: match spec.material.kind {
            WindowMaterialKind::Solid => BackdropMaterial::Solid,
            WindowMaterialKind::Mica => BackdropMaterial::MicaBase,
            WindowMaterialKind::MicaAlt => BackdropMaterial::MicaAlt,
            WindowMaterialKind::Acrylic => BackdropMaterial::AcrylicBase,
        },
        frost: None,
        tint: Some(BackdropTint {
            argb: spec.material.tint.0,
            fallback_argb: packed(spec.floor),
        }),
        glass: None,
        corner_radius_dip: spec.corner_radius_dip,
        // The bar's border lies over its own fill.
        border_thickness_dip: 0.0,
    }
}

fn packed(color: Rgba) -> u32 {
    let [red, green, blue, alpha] = kr_ui::color::rgba_to_u8(color);
    u32::from_be_bytes([alpha, red, green, blue])
}

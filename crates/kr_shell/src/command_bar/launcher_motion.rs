//! Spring motion for the floating command launcher.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use gpui::{
    AnyElement, App, Bounds, CompositorMotionKey, IntoElement as _, Pixels, Window, point, px,
    transformed,
};
use kr_core::model::appearance::MenuMaterialKind;
use kr_ui::{
    ActiveTheme as _,
    tokens::motion::{PopupEntranceMotion, launcher as timing},
};

use crate::chrome::{
    anchored_entrance::AnchoredEntrance, anchored_exit, popup_backdrop::PopupBackdropHandle,
};

#[derive(Default)]
pub(super) struct LauncherMotion {
    entrance: AnchoredEntrance,
    moved_hit_bounds: bool,
}

impl LauncherMotion {
    pub(super) fn start(
        &mut self,
        card: Bounds<Pixels>,
        backdrop: Option<&dyn PopupBackdropHandle>,
        cx: &App,
    ) -> bool {
        let (curve, natural_duration) = timing::curve(true);
        let theme = cx.theme();
        let duration = theme.duration(natural_duration.as_secs_f32() * 1_000.0);
        if duration.is_zero() || !theme.animations_enabled(cx) {
            return false;
        }
        let motion = PopupEntranceMotion {
            started: Instant::now(),
            duration,
            pivot: point(card.center().x, card.origin.y),
            from_offset: point(px(0.0), -timing::DROP),
            from_scale: timing::HIDDEN_SCALE,
            curve,
        };
        if backdrop.is_some_and(|handle| {
            handle.expects_backdrop(cx) && !handle.play_anchor_entrance(motion)
        }) {
            static LOGGED: AtomicBool = AtomicBool::new(false);
            if !LOGGED.load(Ordering::Relaxed) && !LOGGED.swap(true, Ordering::Relaxed) {
                log::info!(target: "krypton_ui::popup_lifecycle",
                    "search: using content fade because the native backdrop could not join the spring");
            }
            return false;
        }
        self.entrance.set_motion(motion);
        true
    }

    pub(super) fn stop(&mut self, backdrop: Option<&dyn PopupBackdropHandle>) {
        self.entrance.stop();
        if let Some(handle) = backdrop {
            handle.stop_anchor_entrance();
        }
    }

    pub(super) fn wrap(
        &mut self,
        child: impl gpui::IntoElement,
        layer: Bounds<Pixels>,
        card: Bounds<Pixels>,
        blur_enabled: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        // The blur changes with every frame, so the scene has to draw it.
        let sample = if blur_enabled {
            self.entrance.sample_in_scene(layer, window, cx)
        } else {
            self.entrance.sample(layer, window, cx)
        };
        let Some(sample) = sample else {
            if std::mem::take(&mut self.moved_hit_bounds) {
                window.set_anchored_popup_hit_bounds(Some(card));
            }
            return child.into_any_element();
        };
        self.moved_hit_bounds = true;
        window.set_anchored_popup_hit_bounds(Some(sample.input_bounds(card)));
        let sigma = timing::BLUR * (1.0 - sample.transform.opacity);
        let layer = transformed(child, sample.transform);
        if blur_enabled && sigma >= timing::BLUR_MIN {
            layer.gaussian_blur(sigma).into_any_element()
        } else {
            layer.into_any_element()
        }
    }
}

pub(super) fn play_exit(
    window: &Window,
    card: Bounds<Pixels>,
    material: MenuMaterialKind,
    backdrop: Option<&dyn PopupBackdropHandle>,
    cx: &App,
) {
    let theme = cx.theme();
    let (curve, natural_duration) = timing::curve(false);
    let duration = theme.duration(natural_duration.as_secs_f32() * 1_000.0);
    if duration.is_zero() || !theme.animations_enabled(cx) {
        return;
    }
    let center = point(card.center().x, card.origin.y);
    anchored_exit::play_sampled(window, center, duration, material, backdrop, cx, |time| {
        let hidden = curve.evaluate(time);
        CompositorMotionKey {
            time,
            offset: point(px(0.0), -timing::DROP * hidden),
            scale: 1.0 + (timing::HIDDEN_SCALE - 1.0) * hidden,
            opacity: (1.0 - hidden).clamp(0.0, 1.0),
            rotation_degrees: 0.0,
        }
    });
}

pub(super) fn blur_enabled(system: kr_ui::SystemColors) -> bool {
    static CONTRAST_LOGGED: AtomicBool = AtomicBool::new(false);
    static EFFECTS_LOGGED: AtomicBool = AtomicBool::new(false);
    let dropped = if system.high_contrast {
        Some((&CONTRAST_LOGGED, "high contrast"))
    } else if system.advanced_effects == Some(false) {
        Some((&EFFECTS_LOGGED, "system transparency disabled"))
    } else {
        None
    };
    if let Some((logged, reason)) = dropped {
        if !logged.load(Ordering::Relaxed) && !logged.swap(true, Ordering::Relaxed) {
            log::info!(target: "krypton_ui::popup_lifecycle", "search: Gaussian blur suppressed by {reason}");
        }
        false
    } else {
        true
    }
}

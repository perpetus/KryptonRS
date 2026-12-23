//! Closing motion is presentation-only. The real popup has already hidden
//! and relinquished its host input ownership before this path can run.

use std::sync::Once;

use gpui::{App, Bounds, CompositorMotion, CompositorMotionKey, Pixels, Window, point, px};
use kr_core::model::appearance::MenuMaterialKind;
use kr_ui::{
    ActiveTheme as _,
    tokens::motion::{
        ARROW_PANEL_EXIT_MS, ARROW_PANEL_EXIT_SCALE, ARROW_PANEL_EXIT_TRAVEL, curves,
    },
};

use super::popup_backdrop::PopupBackdropHandle;

pub(crate) fn play(
    window: &Window,
    card: Bounds<Pixels>,
    rtl: bool,
    material: MenuMaterialKind,
    backdrop: Option<&dyn PopupBackdropHandle>,
    cx: &App,
) {
    let theme = cx.theme();
    let duration = theme.duration(ARROW_PANEL_EXIT_MS);
    if duration.is_zero() || !theme.animations_enabled(cx) {
        return;
    }
    let Some(anchor) = window.anchored_popup_anchor_bounds() else {
        return;
    };
    let opens_above = anchor.center().y > card.center().y;
    let center = point(
        if rtl { card.origin.x } else { card.right() },
        if opens_above {
            card.bottom()
        } else {
            card.origin.y
        },
    );
    let travel = if opens_above {
        ARROW_PANEL_EXIT_TRAVEL
    } else {
        -ARROW_PANEL_EXIT_TRAVEL
    };
    play_sampled(window, center, duration, material, backdrop, cx, |time| {
        let eased = curves::ARROW_PANEL_EXIT.evaluate(time);
        CompositorMotionKey {
            time,
            offset: point(px(0.0), travel * eased),
            scale: 1.0 + (ARROW_PANEL_EXIT_SCALE - 1.0) * eased,
            opacity: 1.0 - eased,
            rotation_degrees: 0.0,
        }
    });
}

pub(crate) fn play_sampled(
    window: &Window,
    center: gpui::Point<Pixels>,
    duration: std::time::Duration,
    material: MenuMaterialKind,
    backdrop: Option<&dyn PopupBackdropHandle>,
    cx: &App,
    sample: impl Fn(f32) -> CompositorMotionKey,
) {
    let backdrop = backdrop.filter(|handle| handle.expects_backdrop(cx));
    if material == MenuMaterialKind::Mica && backdrop.is_some() {
        return;
    }
    const INTERVALS: u16 = 32;
    let mut index = 0_u16;
    let keys: [CompositorMotionKey; INTERVALS as usize + 1] = std::array::from_fn(|_| {
        let time = f32::from(index) / f32::from(INTERVALS);
        index += 1;
        sample(time)
    });
    let motion = || CompositorMotion {
        keys: &keys,
        center,
        duration,
    };
    let result = window.play_anchored_popup_exit(motion(), &mut |hwnd| {
        let Some(handle) = backdrop else {
            return Ok(None);
        };
        let lease = handle.attach_popup_exit(hwnd)?;
        if lease.is_none() {
            return Err(
                std::io::Error::other("active popup material cannot be transferred").into(),
            );
        }
        Ok(lease)
    });
    if let Err(error) = result {
        static LOGGED: Once = Once::new();
        LOGGED.call_once(|| log::warn!("chrome: popup closed without exit motion: {error}"));
    }
}

//! Popup entrance geometry derived from the final placed anchor.

use std::time::Instant;

use gpui::{App, Bounds, Pixels, Point, SubtreeTransform, Window, point, px, size};
use kr_ui::{
    ActiveTheme as _,
    tokens::motion::{ANCHORED_POPUP_OFFSET, ANCHORED_POPUP_SCALE, PopupEntranceMotion, curves},
};

#[derive(Default)]
pub(crate) struct AnchoredEntrance {
    motion: Option<PopupEntranceMotion>,
}

pub(crate) struct PopupSample {
    pub(crate) transform: SubtreeTransform,
    pivot: Point<Pixels>,
}

impl AnchoredEntrance {
    pub(crate) fn start(
        &mut self,
        anchor: Option<Bounds<Pixels>>,
        card: Bounds<Pixels>,
        beside: bool,
        cx: &App,
    ) -> Option<PopupEntranceMotion> {
        self.stop();
        let theme = cx.theme();
        let duration = theme.duration(theme.motion.fast_ms);
        if duration.is_zero() || !theme.animations_enabled(cx) {
            return None;
        }
        let anchor = anchor?;
        let center = anchor.center();
        let pivot = point(
            center.x.clamp(card.origin.x, card.right()),
            center.y.clamp(card.origin.y, card.bottom()),
        );
        let delta = center - card.center();
        let from_offset = if beside {
            point(ANCHORED_POPUP_OFFSET * f32::from(delta.x).signum(), px(0.0))
        } else {
            point(px(0.0), ANCHORED_POPUP_OFFSET * f32::from(delta.y).signum())
        };
        let motion = PopupEntranceMotion {
            started: Instant::now(),
            duration,
            pivot,
            from_offset,
        };
        self.motion = Some(motion);
        Some(motion)
    }

    pub(crate) fn stop(&mut self) {
        self.motion = None;
    }

    pub(crate) fn settle_if_disabled(&mut self, cx: &App) -> bool {
        self.motion.is_some() && !cx.theme().animations_enabled(cx) && self.motion.take().is_some()
    }

    pub(crate) fn sample(
        &mut self,
        layer: Bounds<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<PopupSample> {
        let motion = self.motion?;
        let elapsed = motion.started.elapsed();
        let duration = motion.duration;
        if elapsed >= duration || !cx.theme().animations_enabled(cx) {
            self.stop();
            return None;
        }
        let pivot = motion.pivot;
        let phase = elapsed.as_secs_f32() / duration.as_secs_f32();
        let opacity = curves::TAB_DRAG_SHIFT.evaluate(phase);
        let scale = ANCHORED_POPUP_SCALE + (1.0 - ANCHORED_POPUP_SCALE) * opacity;
        let relative = pivot - layer.origin;
        let origin = point(
            f32::from(relative.x) / f32::from(layer.size.width.max(px(1.0))),
            f32::from(relative.y) / f32::from(layer.size.height.max(px(1.0))),
        );
        window.request_animation_frame();
        Some(PopupSample {
            transform: SubtreeTransform {
                offset: motion.from_offset * (1.0 - opacity),
                origin,
                scale,
                opacity,
                ..SubtreeTransform::default()
            },
            pivot,
        })
    }
}

impl PopupSample {
    pub(crate) fn input_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let origin = self.pivot
            + (bounds.origin - self.pivot) * self.transform.scale
            + self.transform.offset;
        Bounds::new(
            origin,
            size(
                bounds.size.width * self.transform.scale,
                bounds.size.height * self.transform.scale,
            ),
        )
    }
}

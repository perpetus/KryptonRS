//! Popup entrance geometry derived from the final placed anchor.
//!
//! The compositor moves the popup's window as one piece, on the same curve and
//! clock as its native backdrop. Where it can't, the popup draws the entrance
//! itself, frame by frame.

use std::{sync::Once, time::Instant};

use gpui::{
    App, Bounds, CompositorMotion, CompositorMotionKey, Pixels, Point, SubtreeTransform, Window,
    point, px, size,
};
use kr_ui::{
    ActiveTheme as _,
    tokens::motion::{
        ANCHORED_POPUP_OFFSET, ANCHORED_POPUP_SCALE, ARROW_PANEL_ENTER_MS, ARROW_PANEL_EXIT_SCALE,
        ARROW_PANEL_EXIT_TRAVEL, PopupEntranceCurve, PopupEntranceMotion, curves,
    },
};

/// Intervals between the keys that stand in for an entrance's curve.
const INTERVALS: u16 = 32;

#[derive(Default)]
pub(crate) struct AnchoredEntrance {
    motion: Option<PopupEntranceMotion>,
    /// Whether the compositor runs `motion`, once its first frame decided.
    native: Option<bool>,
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
            from_scale: ANCHORED_POPUP_SCALE,
            curve: PopupEntranceCurve::Bezier(curves::TAB_DRAG_SHIFT),
        };
        self.motion = Some(motion);
        Some(motion)
    }

    pub(crate) fn start_arrow(
        &mut self,
        anchor: Option<Bounds<Pixels>>,
        card: Bounds<Pixels>,
        rtl: bool,
        cx: &App,
    ) -> Option<PopupEntranceMotion> {
        self.stop();
        let theme = cx.theme();
        let duration = theme.duration(ARROW_PANEL_ENTER_MS);
        if duration.is_zero() || !theme.animations_enabled(cx) {
            return None;
        }
        let above = anchor?.center().y > card.center().y;
        let motion = PopupEntranceMotion {
            started: Instant::now(),
            duration,
            pivot: point(
                if rtl { card.origin.x } else { card.right() },
                if above { card.bottom() } else { card.origin.y },
            ),
            from_offset: point(
                px(0.0),
                if above {
                    ARROW_PANEL_EXIT_TRAVEL
                } else {
                    -ARROW_PANEL_EXIT_TRAVEL
                },
            ),
            from_scale: ARROW_PANEL_EXIT_SCALE,
            curve: PopupEntranceCurve::Bezier(curves::ARROW_PANEL_EXIT),
        };
        self.motion = Some(motion);
        Some(motion)
    }

    pub(crate) fn set_motion(&mut self, motion: PopupEntranceMotion) {
        self.stop();
        self.motion = Some(motion);
    }

    /// Forgets the entrance. One the compositor runs still ends in place, so a
    /// popup that closes meanwhile needs no more from it.
    pub(crate) fn stop(&mut self) {
        self.motion = None;
        self.native = None;
    }

    pub(crate) fn settle_if_disabled(&mut self, cx: &App) -> bool {
        self.motion.is_some() && !cx.theme().animations_enabled(cx) && self.motion.take().is_some()
    }

    /// How to draw the popup in this frame, or `None` to draw it in place. The
    /// popup has to fill its window and must not be drawn in place by a frame of
    /// its own before the entrance.
    pub(crate) fn sample(
        &mut self,
        layer: Bounds<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<PopupSample> {
        let motion = self.motion?;
        if cx.theme().animations_enabled(cx)
            && *self
                .native
                .get_or_insert_with(|| play_on_compositor(motion, window))
        {
            return None;
        }
        self.sample_in_scene(layer, window, cx)
    }

    /// As [`Self::sample`], for a popup whose content changes along the way.
    pub(crate) fn sample_in_scene(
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
        let progress = motion.curve.evaluate(phase);
        let scale = motion.from_scale + (1.0 - motion.from_scale) * progress;
        let relative = pivot - layer.origin;
        let origin = point(
            f32::from(relative.x) / f32::from(layer.size.width.max(px(1.0))),
            f32::from(relative.y) / f32::from(layer.size.height.max(px(1.0))),
        );
        window.request_animation_frame();
        Some(PopupSample {
            transform: SubtreeTransform {
                offset: motion.from_offset * (1.0 - progress),
                origin,
                scale,
                opacity: progress.clamp(0.0, 1.0),
                ..SubtreeTransform::default()
            },
            pivot,
        })
    }
}

fn play_on_compositor(motion: PopupEntranceMotion, window: &Window) -> bool {
    let Some(composition) = window.window_composition() else {
        return false;
    };
    let elapsed = motion.started.elapsed();
    let remaining = motion.duration.saturating_sub(elapsed);
    if remaining.is_zero() {
        return false;
    }
    let mut index = 0_u16;
    let keys: [CompositorMotionKey; INTERVALS as usize + 1] = std::array::from_fn(|_| {
        let time = f32::from(index) / f32::from(INTERVALS);
        index += 1;
        let at = elapsed + remaining.mul_f32(time);
        let progress = motion
            .curve
            .evaluate((at.as_secs_f32() / motion.duration.as_secs_f32()).min(1.0));
        CompositorMotionKey {
            time,
            offset: motion.from_offset * (1.0 - progress),
            scale: motion.from_scale + (1.0 - motion.from_scale) * progress,
            opacity: progress.clamp(0.0, 1.0),
            rotation_degrees: 0.0,
        }
    });
    composition
        .play_window_motion(
            CompositorMotion {
                keys: &keys,
                center: motion.pivot,
                duration: remaining,
            },
            false,
        )
        .inspect_err(|error| {
            static LOGGED: Once = Once::new();
            LOGGED.call_once(|| {
                log::warn!("chrome: drawing popup entrances frame by frame: {error}");
            });
        })
        .is_ok()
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

//! Popup entrance geometry derived from the final placed anchor.
//!
//! The compositor moves the popup's window as one piece, on the same curve and
//! clock as its native backdrop. Where it can't, the popup draws the entrance
//! itself, frame by frame.

use std::{sync::Once, time::Instant};

use crate::{
    ActiveTheme as _,
    composition_layer::system_composition_enabled,
    last_frame,
    tokens::motion::{
        ANCHORED_POPUP_OFFSET, ANCHORED_POPUP_SCALE, ARROW_PANEL_ENTER_MS, ARROW_PANEL_EXIT_SCALE,
        ARROW_PANEL_EXIT_TRAVEL, DROPDOWN_ENTER_MS, PopupEntranceCurve, PopupEntranceMotion,
        curves,
    },
};
use gpui::{
    App, Bounds, CompositorMotion, CompositorMotionKey, Pixels, Point, SubtreeTransform, Window,
    point, px, size,
};

/// Intervals between the keys that stand in for an entrance's curve.
const INTERVALS: u16 = 32;

/// A popup's entrance, from its first frame until it is in place.
#[derive(Default)]
pub struct AnchoredEntrance {
    motion: Option<PopupEntranceMotion>,
    /// Whether the compositor runs `motion`, once its first frame decided.
    native: Option<bool>,
    /// A last frame is certain for `motion`, which is drawn here.
    ends: bool,
}

/// Where the entrance has the popup in one frame.
pub struct PopupSample {
    pub transform: SubtreeTransform,
    pivot: Point<Pixels>,
}

impl AnchoredEntrance {
    /// The entrance of a window that has drawn nothing yet, which lets the
    /// compositor run it.
    #[must_use]
    pub fn on_new_window(window: &Window) -> Self {
        if system_composition_enabled() {
            // Without it the entrance is drawn frame by frame.
            drop(window.enable_system_composition());
        }
        Self::default()
    }

    /// Grows the popup out of `anchor`, which it opens below, above or `beside`.
    pub fn start(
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

    /// Grows a list out of the field it opens over.
    pub fn start_over(
        &mut self,
        anchor: Option<Bounds<Pixels>>,
        card: Bounds<Pixels>,
        cx: &App,
    ) -> Option<PopupEntranceMotion> {
        let center = anchor?.center();
        self.start_in_place(
            DROPDOWN_ENTER_MS,
            ANCHORED_POPUP_SCALE,
            point(
                center.x.clamp(card.origin.x, card.right()),
                center.y.clamp(card.origin.y, card.bottom()),
            ),
            cx,
        )
    }

    /// Fades the popup in where it is.
    pub fn start_fade(&mut self, ms: f32, cx: &App) -> Option<PopupEntranceMotion> {
        self.start_in_place(ms, 1.0, Point::default(), cx)
    }

    fn start_in_place(
        &mut self,
        ms: f32,
        from_scale: f32,
        pivot: Point<Pixels>,
        cx: &App,
    ) -> Option<PopupEntranceMotion> {
        self.stop();
        let theme = cx.theme();
        let duration = theme.duration(ms);
        if duration.is_zero() || !theme.animations_enabled(cx) {
            return None;
        }
        let motion = PopupEntranceMotion {
            started: Instant::now(),
            duration,
            pivot,
            from_offset: Point::default(),
            from_scale,
            curve: PopupEntranceCurve::Bezier(curves::TAB_DRAG_SHIFT),
        };
        self.motion = Some(motion);
        Some(motion)
    }

    /// Grows an arrow panel out of its corner next to `anchor`.
    pub fn start_arrow(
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

    /// Plays an entrance the caller worked out.
    pub const fn set_motion(&mut self, motion: PopupEntranceMotion) {
        self.stop();
        self.motion = Some(motion);
    }

    /// Forgets the entrance. One the compositor runs still ends in place, so a
    /// popup that closes meanwhile needs no more from it.
    pub const fn stop(&mut self) {
        self.motion = None;
        self.native = None;
        self.ends = false;
    }

    /// Puts the popup in place if animations were turned off meanwhile, and
    /// tells whether that took anything.
    pub fn settle_if_disabled(&mut self, cx: &App) -> bool {
        self.motion.is_some() && !cx.theme().animations_enabled(cx) && self.motion.take().is_some()
    }

    /// How to draw the popup in this frame, or `None` to draw it in place. The
    /// popup has to fill its window and must not be drawn in place by a frame of
    /// its own before the entrance.
    pub fn sample(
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
    pub fn sample_in_scene(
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
        if !std::mem::replace(&mut self.ends, true) {
            last_frame::ensure(duration.saturating_sub(elapsed), window, cx);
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
    /// The part of the window that takes the pointer in this frame.
    #[must_use]
    pub fn input_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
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

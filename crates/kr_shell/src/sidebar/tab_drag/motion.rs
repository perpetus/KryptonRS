//! Visual-only return after a canceled sidebar or strip drag.
use std::time::{Duration, Instant};

use gpui::{CompositorMotion, CompositorMotionKey, Context, Pixels, Point, Window, point};
use kr_ui::{
    ActiveTheme as _,
    tokens::motion::{SIDEBAR_DRAG_SETTLE_MS, curves},
};

use super::{DragPhase, DropTarget, TabDragState};

pub(super) struct GhostReturn {
    start: Instant,
    from: Point<Pixels>,
    duration: Duration,
    retained: bool,
}

impl TabDragState {
    /// Drag ownership ends before starting the decorative return.
    pub(crate) fn return_ghost<T: 'static>(
        &mut self,
        animate: bool,
        window: &Window,
        cx: &Context<T>,
        access: fn(&mut T) -> &mut Self,
    ) {
        let duration = cx.theme().duration(SIDEBAR_DRAG_SETTLE_MS);
        if !animate
            || !(self.is_dragging() || self.held_for_drop)
            || duration.is_zero()
            || self.pointer == self.origin
        {
            self.clear();
            return;
        }
        self.phase = DragPhase::Idle;
        self.held_for_drop = false;
        self.target = DropTarget::None;
        let start = Instant::now();
        let mut animation = GhostReturn {
            start,
            from: self.pointer,
            duration,
            retained: false,
        };
        if let Some((composition, surface)) = window.window_composition().zip(self.ghost.surface)
            && let Some(offset) = self.ghost.offset
        {
            let final_offset = offset + self.origin - self.pointer;
            let keys = return_keys(offset, final_offset);
            match composition.play_compositor_motion(
                surface,
                CompositorMotion {
                    keys: &keys,
                    center: point(Pixels::ZERO, Pixels::ZERO),
                    duration,
                },
            ) {
                Ok(finished) => {
                    animation.retained = true;
                    // The compositor's last offset differs from the last input offset.
                    self.ghost.offset = Some(final_offset);
                    cx.spawn_in(window, async move |weak, cx| {
                        finished.await;
                        drop(cx.update(|window, cx| {
                            drop(weak.update(cx, |view, cx| {
                                let drag = access(view);
                                if drag
                                    .ghost_return
                                    .as_ref()
                                    .is_some_and(|animation| animation.start == start)
                                {
                                    drag.stop_ghost_return(window);
                                    cx.notify();
                                }
                            }));
                        }));
                    })
                    .detach();
                }
                Err(error) => {
                    self.ghost.failed = true;
                    self.ghost.offset = None;
                    self.ghost.surface = None;
                    drop(composition.remove_surface(surface));
                    super::ghost::report_ghost_fallback(&error);
                }
            }
        } else {
            self.ghost.offset = None;
        }
        self.ghost_return = Some(animation);
    }

    fn stop_ghost_return(&mut self, window: &Window) {
        if self
            .ghost_return
            .as_ref()
            .is_some_and(|animation| animation.retained)
            && let Some((composition, surface)) =
                window.window_composition().zip(self.ghost.surface)
        {
            drop(composition.stop_compositor_motion(surface));
            self.ghost.offset = None;
        }
        self.clear();
    }

    pub(crate) fn tick_ghost_return<T: 'static>(
        &mut self,
        animate: bool,
        window: &Window,
        cx: &Context<T>,
        access: fn(&mut T) -> &mut Self,
    ) {
        let Some(animation) = self.ghost_return.as_ref() else {
            return;
        };
        if !animate {
            if animation.retained
                && let Some(surface) = self.ghost.surface
            {
                self.ghost.offset = None;
                let weak = cx.entity().downgrade();
                window.on_next_frame(move |window, cx| {
                    drop(weak.update(cx, |view, _| {
                        let drag = access(view);
                        if !drag.shows_ghost()
                            && let Some(composition) = window.window_composition()
                        {
                            drop(composition.stop_compositor_motion(surface));
                        }
                    }));
                });
            }
            self.clear();
            return;
        }
        if animation.retained {
            return;
        }
        let elapsed = animation.start.elapsed();
        if elapsed >= animation.duration {
            self.clear();
            return;
        }
        self.pointer = interpolate(
            animation.from,
            self.origin,
            elapsed.as_secs_f32() / animation.duration.as_secs_f32(),
        );
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| drop(weak.update(cx, |_, cx| cx.notify())));
    }
}

fn interpolate(from: Point<Pixels>, to: Point<Pixels>, time: f32) -> Point<Pixels> {
    from + (to - from) * curves::SIDEBAR_DRAG_SETTLE.evaluate(time)
}

fn return_keys(from: Point<Pixels>, to: Point<Pixels>) -> [CompositorMotionKey; 33] {
    std::array::from_fn(|index| {
        let time = f32::from(u8::try_from(index).unwrap_or(32)) / 32.0;
        CompositorMotionKey {
            time,
            offset: interpolate(from, to, time),
            scale: 1.0,
            opacity: 1.0,
            rotation_degrees: 0.0,
        }
    })
}

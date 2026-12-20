//! Starts the retained workspace gradient without leasing its view.

use std::{sync::Once, time::Instant};

use gpui::{App, Bounds, Context, ImageId, Pixels, Subscription, Task, WeakEntity, Window};
use kr_ui::compositor_backdrop::{BackdropBlend, CompositorBackdrop, backdrop_compositor};

use super::gradient_renderer::GradientSurface;

#[derive(Clone, Copy, PartialEq)]
struct Request {
    previous: ImageId,
    target: ImageId,
    previous_bounds: Bounds<Pixels>,
    target_bounds: Bounds<Pixels>,
    started: Instant,
}

#[derive(Default)]
struct RetainedBlend {
    requested: Option<Request>,
    visual: Option<Box<dyn CompositorBackdrop>>,
    completed: Option<Task<()>>,
    _visibility: Option<Subscription>,
    active: bool,
    failed: bool,
}

pub(super) fn retain(
    backdrop: WeakEntity<GradientSurface>,
    blend: BackdropBlend,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(factory) = backdrop_compositor(cx)
        .filter(|_| window.window_composition().is_some() && window.is_visible())
    else {
        return false;
    };
    let layer = window.use_keyed_state(
        "workspace-backdrop-blend",
        cx,
        |window, cx: &mut Context<RetainedBlend>| {
            let weak = cx.weak_entity();
            RetainedBlend {
                _visibility: Some(window.observe_window_visibility(move |event, _, cx| {
                    if !event.is_visible() {
                        drop(weak.update(cx, |layer, _| {
                            layer.requested = None;
                            layer.active = false;
                            layer.visual = None;
                            layer.completed = None;
                        }));
                    }
                })),
                ..RetainedBlend::default()
            }
        },
    );
    let request = Request {
        previous: blend.previous.image.id,
        target: blend.target.image.id,
        previous_bounds: blend.previous.bounds,
        target_bounds: blend.target.bounds,
        started: blend.started,
    };
    let current = layer.read(cx);
    if current.failed || current.requested == Some(request) {
        return current.active;
    }
    layer.update(cx, |state, cx| {
        state.requested = Some(request);
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let changed = weak.update(cx, |state, cx| {
                if !window.is_visible() || state.requested != Some(request) {
                    return false;
                }
                let visual = state.visual.get_or_insert_with(factory);
                let active = match visual.update(window, &blend) {
                    Ok(()) => {
                        static LOGGED: Once = Once::new();
                        LOGGED.call_once(|| {
                            log::warn!("composition probe: retained workspace backdrop attached");
                        });
                        true
                    }
                    Err(error) => {
                        static LOGGED: Once = Once::new();
                        LOGGED.call_once(|| {
                            log::warn!(
                                "chrome: using demand frames for workspace backdrop: {error}"
                            );
                        });
                        state.failed = true;
                        state.visual = None;
                        false
                    }
                };
                state.completed = active.then(|| {
                    cx.spawn(async move |weak, cx| {
                        let delay = blend.duration.saturating_sub(blend.started.elapsed());
                        cx.background_executor().timer(delay).await;
                        let matching =
                            weak.read_with(cx, |state, _| state.requested == Some(request));
                        if matching.unwrap_or(false) {
                            drop(backdrop.update(cx, |backdrop, cx| {
                                backdrop.discard_completed_blend(Instant::now());
                                cx.notify();
                            }));
                        }
                    })
                });
                std::mem::replace(&mut state.active, active) != active
            });
            if changed.unwrap_or(false) {
                window.refresh();
            }
        });
        state.active
    })
}

//! Retained loading capsule below the address pill's foreground controls.

use std::{cell::Cell, rc::Rc, sync::Once};

use gpui::{
    AnyElement, App, Bounds, CompositionSurfaceId, Context, ElementId, Entity, IntoElement as _,
    Pixels, Subscription, Window, canvas, prelude::*,
};
use kr_ui::{
    composition_layer::system_composition_probe_enabled,
    compositor_progress::{
        ProgressPlacement, ProgressVisual, ProgressVisualSpec, progress_compositor,
    },
};

use super::progress::AddressProgressState;

#[derive(Default)]
struct Layer {
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    visual: Option<Box<dyn ProgressVisual>>,
    request: Option<(Pixels, ProgressVisualSpec)>,
    phase: LayerPhase,
    _visibility_observer: Option<Subscription>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum LayerPhase {
    #[default]
    Idle,
    Pending,
    Active,
    Failed,
}

impl Layer {
    fn stop(&mut self) {
        if let Some(visual) = self.visual.as_mut() {
            visual.stop();
        }
        self.request = None;
        if self.phase != LayerPhase::Failed {
            self.phase = LayerPhase::Idle;
        }
    }

    fn apply(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.phase != LayerPhase::Pending {
            return;
        }
        let Some(((radius, spec), bounds)) =
            self.request.zip(self.bounds.get()).filter(|(_, bounds)| {
                bounds.size.width > Pixels::ZERO && bounds.size.height > Pixels::ZERO
            })
        else {
            self.stop();
            return;
        };
        let Some(factory) = progress_compositor(cx) else {
            self.stop();
            return;
        };
        let visual = self.visual.get_or_insert_with(|| factory(window));
        let placement = ProgressPlacement {
            bounds,
            radius,
            scale: window.scale_factor(),
        };
        if let Err(error) = visual.update(window, placement, spec) {
            static LOGGED: Once = Once::new();
            LOGGED.call_once(|| log::warn!("chrome: loading capsule uses demand frames: {error}"));
            self.visual = None;
            self.phase = LayerPhase::Failed;
            cx.notify();
        } else {
            self.phase = LayerPhase::Active;
        }
    }
}

pub(crate) struct RetainedProgress {
    pub(crate) foreground: CompositionSurfaceId,
    pub(crate) bounds_probe: AnyElement,
}

pub(crate) fn retain(
    id: ElementId,
    progress: &Entity<AddressProgressState>,
    radius: Pixels,
    sidebar: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<RetainedProgress> {
    if !system_composition_probe_enabled() || progress_compositor(cx).is_none() {
        return None;
    }
    let foreground = window.window_composition()?.overlay_surface();
    let layer = window.use_keyed_state(id, cx, |window, cx: &mut Context<Layer>| {
        let weak = cx.weak_entity();
        Layer {
            _visibility_observer: Some(window.observe_window_visibility(
                move |visibility, window, cx| {
                    if visibility.is_visible() {
                        window.refresh();
                    } else {
                        drop(weak.update(cx, |layer, _| layer.stop()));
                    }
                },
            )),
            ..Layer::default()
        }
    });
    let phase = layer.read(cx).phase;
    if phase == LayerPhase::Failed {
        return None;
    }

    let eligible = window.is_visible() && progress.read(cx).compositor_eligible(sidebar, cx);
    let spec = eligible
        .then(|| progress.update(cx, |state, cx| state.native_sample(cx)))
        .flatten();
    let Some(spec) = spec else {
        if phase == LayerPhase::Pending || phase == LayerPhase::Active {
            layer.update(cx, |layer, _| layer.stop());
        }
        return None;
    };

    let bounds = layer.update(cx, |state, cx| {
        state.request = Some((radius, spec));
        if state.phase != LayerPhase::Pending {
            state.phase = LayerPhase::Pending;
            let weak = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                drop(weak.update(cx, |state, cx| state.apply(window, cx)));
            });
        }
        Rc::clone(&state.bounds)
    });
    Some(RetainedProgress {
        foreground,
        bounds_probe: canvas(move |rect, _, _| bounds.set(Some(rect)), |_, (), _, _| {})
            .absolute()
            .inset_0()
            .into_any_element(),
    })
}

//! Measure the notes in GPUI, then advance their retained visual off-scene.

use std::{cell::Cell, rc::Rc, sync::Once};

use gpui::{
    AnyElement, App, Context, Entity, IntoElement as _, Pixels, Rgba, Subscription, Task, Window,
    canvas, prelude::*,
};
use kr_core::core::ids::MediaId;
use kr_ui::{
    compositor_sprite::{
        CompositorSprite, SpritePlacement, SpriteSheet, SpriteTimeline, sprite_compositor,
    },
    sprite_icon::playback_sprite_sheet,
};

#[derive(Default)]
struct Layer {
    placement: Rc<Cell<Option<SpritePlacement>>>,
    queued: Rc<Cell<bool>>,
    visual: Option<Box<dyn CompositorSprite>>,
    request: Option<(SpriteSheet, SpriteTimeline)>,
    active: bool,
    failed: bool,
    fade_stop: Option<Task<()>>,
    _visibility: Option<Subscription>,
}

impl Layer {
    fn clear(&mut self) {
        self.fade_stop = None;
        self.request = None;
        self.active = false;
        if let Some(visual) = self.visual.as_mut() {
            visual.stop();
        }
    }

    fn apply(&mut self, window: &Window, cx: &App) -> bool {
        self.queued.set(false);
        let Some((request, time)) = self.request.as_ref() else {
            return false;
        };
        let Some(geometry) = self.placement.get() else {
            return false;
        };
        let Some(factory) = sprite_compositor(cx).filter(|_| window.is_visible() && !self.failed)
        else {
            return false;
        };
        let visual = self.visual.get_or_insert_with(factory);
        let active = match visual.update(window, request, geometry, *time) {
            Ok(()) => true,
            Err(error) => {
                static LOGGED: Once = Once::new();
                LOGGED.call_once(|| {
                    log::warn!("media: using demand frames for playback notes: {error}");
                });
                self.failed = true;
                self.visual = None;
                self.fade_stop = None;
                false
            }
        };
        std::mem::replace(&mut self.active, active) != active
    }

    fn replace(&mut self, sheet: SpriteSheet, time: SpriteTimeline, cx: &Context<Self>) {
        let time_changed = self
            .request
            .as_ref()
            .is_none_or(|(_, previous)| *previous != time);
        self.request = Some((sheet, time));
        if time_changed {
            self.fade_stop = (!time.playing).then(|| {
                cx.spawn(async move |weak, cx| {
                    let delay = time.fade.saturating_sub(time.fade_started.elapsed());
                    cx.background_executor().timer(delay).await;
                    drop(weak.update(cx, |state, _| {
                        if state
                            .request
                            .as_ref()
                            .is_some_and(|(_, current)| *current == time)
                        {
                            state.clear();
                        }
                    }));
                })
            });
        }
    }
}

fn queue(queued: &Cell<bool>, owner: gpui::WeakEntity<Layer>, window: &Window) {
    if !queued.replace(true) {
        window.on_next_frame(move |window, cx| {
            if owner
                .update(cx, |state, cx| state.apply(window, cx))
                .unwrap_or(false)
            {
                window.refresh();
            }
        });
    }
}

pub(super) struct NotesProbe {
    pub(super) element: AnyElement,
    pub(super) active: bool,
}

pub(super) fn prepare(
    id: MediaId,
    tile: Pixels,
    ink: Rgba,
    time: SpriteTimeline,
    window: &mut Window,
    cx: &mut App,
) -> Option<NotesProbe> {
    sprite_compositor(cx)?;
    window.window_composition()?;
    let layer: Entity<Layer> = window.use_keyed_state(
        ("composited-playback-notes", id.get()),
        cx,
        |window, cx: &mut Context<Layer>| {
            let weak = cx.weak_entity();
            Layer {
                _visibility: Some(window.observe_window_visibility(
                    move |visibility, window, cx| {
                        if visibility.is_visible() {
                            window.refresh();
                        } else {
                            drop(weak.update(cx, |state, _| state.clear()));
                        }
                    },
                )),
                ..Layer::default()
            }
        },
    );
    if layer.read(cx).failed {
        return None;
    }
    let Some(sheet) = playback_sprite_sheet(tile, ink, window, cx).filter(|_| window.is_visible())
    else {
        if layer.read(cx).active {
            layer.update(cx, |state, _| state.clear());
        }
        return None;
    };
    let state = layer.read(cx);
    if state
        .request
        .as_ref()
        .is_none_or(|(previous, previous_time)| {
            previous.image.id != sheet.image.id || *previous_time != time
        })
    {
        layer.update(cx, |state, cx| {
            state.replace(sheet, time, cx);
            queue(&state.queued, cx.weak_entity(), window);
        });
    }
    let state = layer.read(cx);
    let placement = Rc::clone(&state.placement);
    let queued = Rc::clone(&state.queued);
    let weak = layer.downgrade();
    Some(NotesProbe {
        active: state.active,
        element: canvas(
            move |bounds, window, _| {
                let geometry = SpritePlacement {
                    bounds: window.visual_bounds(bounds),
                    clip: window.visual_bounds(window.content_mask().bounds),
                };
                if placement.replace(Some(geometry)) != Some(geometry) {
                    queue(&queued, weak, window);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    })
}

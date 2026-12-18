//! Passive download flight drawn once and moved by the Windows compositor.

use std::{rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyWindowHandle, App, Bounds, CompositorMotion,
    CompositorMotionKey, Context, IntoElement, Radians, Render, RenderOnce, Rgba, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::presentation::library::download_arrival::{
    download_arrival_keys, download_arrival_targets,
};
use kr_ui::{ActiveTheme as _, IconRole, IconView, tokens::library::DOWNLOAD_ARRIVAL};

use super::{DownloadShelf, colors};
use crate::chrome::backdrop::core_color_to_rgba;

#[derive(Default)]
pub(super) struct FlightState {
    serial: u64,
    popup: Option<WindowHandle<Flight>>,
    warned: bool,
}

impl DownloadShelf {
    pub(super) fn refresh_arrival(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let session = session.read(cx);
        let serial = session.store().library().download_start_serial;
        let allowed =
            session.presented() && cx.theme().animations_enabled(cx) && !session.layout().quick;
        if !allowed {
            self.arrival.serial = serial;
            self.stop_arrival(cx);
            return;
        }
        if serial == 0 || self.arrival.serial == serial {
            return;
        }
        self.arrival.serial = serial;
        let shelf = cx.weak_entity();
        let host = Rc::clone(session.host());
        cx.defer(move |cx| {
            host.with_popup_anchor(
                Box::new(move |parent, cx| {
                    if let Some(shelf) = shelf.upgrade() {
                        shelf.update(cx, |shelf, cx| shelf.start_arrival(serial, parent, cx));
                    }
                }),
                cx,
            );
        });
    }

    fn start_arrival(&mut self, serial: u64, parent: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.arrival.serial != serial || !cx.theme().animations_enabled(cx) {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        if !model.presented() || model.store().library().download_start_serial != serial {
            return;
        }
        let client = model.window_state().client;
        let layout = model.layout();
        let sidebar = layout.tabs == kr_core::model::layout::TabLayout::Vertical;
        let button = if sidebar {
            self.sidebar_button.get()
        } else {
            self.toolbar_button.get()
        };
        let control = model.surface_bounds_to_frame(sidebar, button);
        let Some((from, to)) = download_arrival_targets(client, &layout, control) else {
            return;
        };
        let (offset_x, offset_y) =
            model.parent_offset_in_frame(parent.window_id(), &layout, client);
        let host = Rc::clone(model.host());
        let ink = core_color_to_rgba(colors(model, cx).accent);
        let theme = cx.theme();
        let visual = FlightVisual {
            outer: theme.palette.button_hover,
            inner: theme.palette.overlay,
            ink,
            key: resting_key(),
        };
        let duration = theme.duration(DOWNLOAD_ARRIVAL.duration_ms);
        let keys: Rc<[_]> = download_arrival_keys(client, from, to)
            .map(|key| CompositorMotionKey {
                time: key.time,
                offset: point(px(key.offset.x), px(key.offset.y)),
                scale: key.scale,
                opacity: key.opacity,
                rotation_degrees: key.rotation_degrees,
            })
            .collect();
        self.stop_arrival(cx);
        let extent = size(px(client.width), px(client.height));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                extent,
            ))),
            titlebar: None,
            focus: false,
            kind: WindowKind::AnchoredPopup(PopupOptions {
                parent,
                anchor_rect: Bounds::new(
                    point(px(client.x - offset_x), px(client.y - offset_y)),
                    extent,
                ),
                anchor: PopupAnchor::TopLeft,
                gravity: PopupGravity::BottomRight,
                constraint_adjustment: PopupConstraintAdjustment::empty(),
                offset: point(px(0.0), px(0.0)),
                grab: false,
            }),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let open = cx.open_window(options, move |window, cx| {
            host.configure_passive_popup(window);
            let compositor = window.enable_system_composition().is_ok();
            cx.new(|_| Flight {
                visual,
                compositor,
                ready: false,
                fallback: None,
            })
        });
        cx.spawn(async move |shelf, cx| {
            let Ok(popup) = open.await else { return; };
            let valid = shelf.update(cx, |shelf, cx| {
                let valid = shelf.arrival.serial == serial && shelf.session.upgrade()
                    .is_some_and(|session| session.read(cx).presented())
                    && cx.theme().animations_enabled(cx);
                if valid {
                    shelf.arrival.popup = Some(popup);
                }
                valid
            }).unwrap_or(false);
            if !valid {
                let _removed = popup.update(cx, |_, window, _| window.remove_window());
                return;
            }
            let complete = popup.update(cx, |view, window, cx| {
                if !view.compositor { return None; }
                let composition = window.window_composition()?;
                let completion = composition.play_compositor_motion(composition.base_surface(), CompositorMotion {
                    keys: &keys,
                    center: point(DOWNLOAD_ARRIVAL.size / 2.0, DOWNLOAD_ARRIVAL.size / 2.0),
                    duration,
                }).ok()?;
                view.ready = true;
                cx.notify();
                Some(completion)
            }).ok().flatten();
            if let Some(complete) = complete {
                complete.await;
            } else {
                let _warned = shelf.update(cx, |shelf, _| {
                    if !std::mem::replace(&mut shelf.arrival.warned, true) {
                        log::warn!("downloads: using the GPUI arrival fallback because compositor motion is unavailable");
                    }
                });
                let _started = popup.update(cx, |view, _, cx| {
                    view.fallback = Some((keys, duration));
                    cx.notify();
                });
                cx.background_executor().timer(duration).await;
            }
            let _finished = shelf.update(cx, |shelf, _| {
                if shelf.arrival.serial == serial {
                    shelf.arrival.popup = None;
                }
            });
            let _removed = popup.update(cx, |_, window, _| window.remove_window());
        }).detach();
    }

    fn stop_arrival(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = self.arrival.popup.take() {
            cx.defer(move |cx| {
                let _removed = popup.update(cx, |_, window, _| window.remove_window());
            });
        }
    }
}

struct Flight {
    visual: FlightVisual,
    compositor: bool,
    ready: bool,
    fallback: Option<(Rc<[CompositorMotionKey]>, Duration)>,
}

impl Render for Flight {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().map(|el| {
            if let Some((keys, duration)) = &self.fallback {
                let keys = Rc::clone(keys);
                el.child(self.visual.with_animation(
                    "download-flight-fallback",
                    Animation::new(*duration),
                    move |mut visual, t| {
                        visual.key = sample(&keys, t);
                        visual
                    },
                ))
            } else if self.ready {
                el.child(self.visual)
            } else {
                el
            }
        })
    }
}

#[derive(Clone, Copy, IntoElement)]
struct FlightVisual {
    outer: Rgba,
    inner: Rgba,
    ink: Rgba,
    key: CompositorMotionKey,
}

impl RenderOnce for FlightVisual {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = DOWNLOAD_ARRIVAL;
        let key = self.key;
        let center_adjust = (t.size - t.size * key.scale) / 2.0;
        div()
            .absolute()
            .top(key.offset.y + center_adjust)
            .left(key.offset.x + center_adjust)
            .size(t.size * key.scale)
            .p(t.ring * key.scale)
            .rounded_full()
            .bg(self.outer)
            .opacity(key.opacity)
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(self.inner)
                    .child(
                        IconView::new(IconRole::ArrowDownload)
                            .color(self.ink)
                            .size(t.size * t.icon_ratio * key.scale)
                            .rotation(Radians(key.rotation_degrees.to_radians())),
                    ),
            )
    }
}

fn resting_key() -> CompositorMotionKey {
    CompositorMotionKey {
        time: 0.0,
        offset: point(px(0.0), px(0.0)),
        scale: 1.0,
        opacity: 1.0,
        rotation_degrees: 0.0,
    }
}

fn sample(keys: &[CompositorMotionKey], t: f32) -> CompositorMotionKey {
    let next = keys.partition_point(|key| key.time < t);
    let Some(&left) = keys.get(next.saturating_sub(1)) else {
        return resting_key();
    };
    let Some(right) = keys.get(next) else {
        return left;
    };
    let span = right.time - left.time;
    if span <= 0.0 {
        return left;
    }
    let ratio = (t - left.time) / span;
    let lerp = |left, right| left + (right - left) * ratio;
    CompositorMotionKey {
        time: t,
        offset: point(
            px(lerp(f32::from(left.offset.x), f32::from(right.offset.x))),
            px(lerp(f32::from(left.offset.y), f32::from(right.offset.y))),
        ),
        scale: lerp(left.scale, right.scale),
        opacity: lerp(left.opacity, right.opacity),
        rotation_degrees: lerp(left.rotation_degrees, right.rotation_degrees),
    }
}

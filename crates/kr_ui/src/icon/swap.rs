//! Two-layer bounded crossfade for retained live icon artwork.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, IntoElement, Pixels, Radians, Rgba, SharedString, SubtreeTransform,
    Transformation, Window, div, prelude::*, svg,
};

use crate::{
    ActiveTheme as _,
    tokens::{chrome::ICON_PACKS, motion::curves},
};

#[derive(Clone)]
pub(super) struct Artwork {
    pub(super) base: Option<SharedString>,
    pub(super) accent: Option<(SharedString, Rgba)>,
    pub(super) ink: Rgba,
    pub(super) rotation: Option<Radians>,
}

#[derive(Default)]
struct Swap {
    front: Option<Artwork>,
    back: Option<Artwork>,
    started: Option<Instant>,
}

impl Artwork {
    pub(super) fn render(
        self,
        size: Pixels,
        animate: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let duration = cx.theme().duration(ICON_PACKS.swap_ms);
        if !animate || !cx.theme().animations_enabled(cx) || duration.is_zero() {
            return self.layer(size);
        }
        let state =
            window.use_keyed_state(
                "live-icon-artwork",
                cx,
                |_, _| RefCell::new(Swap::default()),
            );
        let now = Instant::now();
        let previous = state.read(cx).borrow_mut().update(&self, now, duration);
        let Some((previous, t)) = previous else {
            return self.layer(size);
        };
        window.request_animation_frame();
        let base_scale = ICON_PACKS.swap_scale;
        div()
            .relative()
            .size(size)
            .child(div().absolute().inset_0().child(gpui::transformed(
                previous.layer(size),
                SubtreeTransform {
                    scale: 1.0 + (base_scale - 1.0) * t,
                    opacity: 1.0 - t,
                    ..Default::default()
                },
            )))
            .child(gpui::transformed(
                self.layer(size),
                SubtreeTransform {
                    scale: base_scale + (1.0 - base_scale) * t,
                    opacity: t,
                    ..Default::default()
                },
            ))
            .into_any_element()
    }

    fn layer(self, size: Pixels) -> AnyElement {
        let rotation = self.rotation;
        let svg_icon = |path, ink| {
            svg()
                .path(path)
                .size(size)
                .text_color(ink)
                .when_some(rotation, |element, angle| {
                    element.with_transformation(Transformation::rotate(angle))
                })
        };
        div()
            .relative()
            .flex_none()
            .size(size)
            .flex()
            .items_center()
            .justify_center()
            .when_some(self.base, |el, path| el.child(svg_icon(path, self.ink)))
            .when_some(self.accent, |el, (path, accent)| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon(path, accent)),
                )
            })
            .into_any_element()
    }
}

impl Swap {
    fn update(
        &mut self,
        next: &Artwork,
        now: Instant,
        duration: Duration,
    ) -> Option<(Artwork, f32)> {
        if let Some(previous) = self.front.replace(next.clone())
            && previous.base != next.base
        {
            // Match the WinUI swap's Settle before replacing the active front.
            self.started = Some(now);
            self.back = Some(previous);
        }
        let elapsed = now.saturating_duration_since(self.started?);
        if elapsed >= duration {
            self.started = None;
            self.back = None;
            return None;
        }
        let fraction =
            curves::ICON_PACK_SWAP.evaluate(elapsed.as_secs_f32() / duration.as_secs_f32());
        self.back.clone().map(|previous| (previous, fraction))
    }
}

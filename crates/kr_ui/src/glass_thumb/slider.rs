//! A slider's track and glass thumb. The slider around it answers the pointer
//! and the keys.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, ElementId, Entity, IntoElement, Pixels, Render, RenderOnce, Rgba, Window,
    canvas, prelude::*,
};

use super::{
    Grip, LastPicture, Parts, centred, clock, image::Capsule, lens, paint, pixels_of, whole,
};
use crate::tokens::glass_controls::{SLIDER_THUMB, SLIDER_TRACK, THUMB};

/// The resting thumb's sides over the track's height.
const REST_WIDTH: f32 = SLIDER_THUMB.width * SLIDER_THUMB.rest_scale / SLIDER_THUMB.track_height;
const REST_HEIGHT: f32 = SLIDER_THUMB.height * SLIDER_THUMB.rest_scale / SLIDER_THUMB.track_height;

/// Fills its parent, with the track along the middle.
#[derive(IntoElement)]
pub struct GlassSlider {
    id: ElementId,
    look: SliderLook,
    held: bool,
}

#[derive(Clone, Copy, Debug)]
struct SliderLook {
    fraction: f32,
    track: Pixels,
    track_color: Rgba,
    fill_color: Rgba,
    thumb_color: Rgba,
}

impl GlassSlider {
    /// `fraction` is the filled part of the track; `held` whether the pointer
    /// has the thumb.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        fraction: f32,
        held: bool,
        track: Pixels,
        fill: Rgba,
    ) -> Self {
        Self {
            id: id.into(),
            look: SliderLook {
                fraction: fraction.clamp(0.0, 1.0),
                track,
                track_color: SLIDER_TRACK,
                fill_color: fill,
                thumb_color: THUMB,
            },
            held,
        }
    }

    /// Takes another track and thumb colour.
    #[must_use]
    pub const fn colors(mut self, track: Rgba, thumb: Rgba) -> Self {
        self.look.track_color = track;
        self.look.thumb_color = thumb;
        self
    }

    /// Width of the resting thumb on a `track` this high. Its centre stays
    /// half of this away from either end.
    #[must_use]
    pub fn thumb_width(track: Pixels) -> Pixels {
        track * REST_WIDTH
    }
}

/// The view apart from the keyed state around it, whose changes redraw the
/// view it is used in.
struct Held(Entity<SliderView>);

struct SliderView {
    look: SliderLook,
    grip: Grip,
    last: LastPicture,
}

impl RenderOnce for GlassSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, look, held } = self;
        let clock = clock(cx);
        let state = window.use_keyed_state(id, cx, |_, cx| {
            Held(cx.new(|_| SliderView {
                look,
                grip: Grip::rest(&SLIDER_THUMB, clock),
                last: LastPicture::default(),
            }))
        });
        let view = state.read(cx).0.clone();
        view.update(cx, |view, _| {
            view.look = look;
            view.grip.hold(held, &SLIDER_THUMB, clock);
        });
        view
    }
}

impl Render for SliderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clock = clock(cx);
        if self.grip.moving(clock) {
            window.request_animation_frame();
        }
        let look = self.look;
        let pose = self.grip.pose(clock);
        let last = Rc::clone(&self.last);
        canvas(
            |_, _, _| {},
            move |area, (), window, _| {
                let (origin, parts) = look.parts(area, window.scale_factor());
                let glass = (&SLIDER_THUMB, &*lens::SLIDER_LENS);
                paint(&parts, pose, glass, origin, &last, window);
            },
        )
        .absolute()
        .inset_0()
    }
}

impl SliderLook {
    fn parts(&self, area: Bounds<Pixels>, scale: f32) -> (gpui::Point<Pixels>, Parts) {
        let (origin, width, height) = pixels_of(area, scale);
        let track = whole(self.track, scale);
        let exact = f32::from(self.track) * scale;
        let top = ((height - track) / 2.0).round();
        let thumb_width = (exact * REST_WIDTH).round();
        let thumb_height = centred(exact * REST_HEIGHT, track);
        let left = ((width - thumb_width).max(0.0) * self.fraction).round();
        let thumb = Capsule::new(
            left,
            top + (track - thumb_height) / 2.0,
            thumb_width,
            thumb_height,
        );
        let parts = Parts {
            track: Capsule::new(0.0, top, width, track),
            track_color: self.track_color,
            fill: Some((
                Capsule::new(0.0, top, thumb.center.0, track),
                self.fill_color,
            )),
            thumb,
            thumb_color: self.thumb_color,
        };
        (origin, parts)
    }
}

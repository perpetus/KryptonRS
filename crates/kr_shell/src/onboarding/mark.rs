//! The product mark, drawn stroke by stroke (`onboarding_mark.cpp`).

use std::{sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Div, RenderImage, div, img};
use kr_ui::tokens::{
    motion::curves,
    settings::{ONBOARDING, ONBOARDING_MARK, OnboardingMarkTokens},
};

use super::motion::{Clock, Tween};
use crate::chrome::krypton_mark::{MarkFrame, MarkLight, STROKES, rasterize_mark};

const MARK: &OnboardingMarkTokens = &ONBOARDING_MARK;

pub(super) struct Mark {
    drawn: [Tween; STROKES],
    /// The last image, with the pixels per side and progress it shows.
    image: Option<(u32, [u32; STROKES], Arc<RenderImage>)>,
    /// Images it no longer shows, still held by the window's atlas.
    spent: Vec<Arc<RenderImage>>,
}

impl Mark {
    pub(super) const fn new(now: Instant) -> Self {
        Self {
            drawn: [Tween::rest(1.0, now); STROKES],
            image: None,
            spent: Vec::new(),
        }
    }

    /// Draws the strokes again, one after another.
    pub(super) fn draw(&mut self, clock: Clock) {
        for (index, drawn) in self.drawn.iter_mut().enumerate() {
            *drawn = Tween::run(
                0.0,
                1.0,
                ONBOARDING.card_fade_ms,
                MARK.draw_stagger_ms * index as f32,
                curves::ONBOARDING_EASE_OUT,
                clock,
            );
        }
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.drawn.iter().any(|drawn| drawn.moving(now))
    }

    /// The images to free since the last call.
    pub(super) fn take_spent(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.spent)
    }

    pub(super) fn element(&mut self, now: Instant, scale: f32) -> AnyElement {
        let side = side_pixels(scale);
        let progress = self.drawn.map(|drawn| drawn.value(now));
        let drawn = progress.map(f32::to_bits);
        let fresh = self
            .image
            .as_ref()
            .is_some_and(|(size, shown, _)| *size == side && *shown == drawn);
        if !fresh {
            self.spent
                .extend(self.image.take().map(|(_, _, image)| image));
            let frame = MarkFrame {
                drawn: progress,
                light: MarkLight::None,
                glossy: false,
            };
            self.image = rasterize_mark(side, frame).map(|image| (side, drawn, image));
        }
        let frame: Div = div().flex_none().size(MARK.size);
        match &self.image {
            Some((_, _, image)) => frame
                .child(img(Arc::clone(image)).size_full())
                .into_any_element(),
            None => frame.into_any_element(),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The mark is under a hundred DIPs at a finite display scale"
)]
fn side_pixels(scale: f32) -> u32 {
    (f32::from(MARK.size) * scale.clamp(0.5, 8.0)).ceil() as u32
}

//! The picture of the page on the hover card. A new one fades in under the old
//! one, which also stands in for a picture that the browser is still taking.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::RenderImage;

#[derive(Clone)]
pub(super) enum Picture {
    Page(Arc<RenderImage>),
    /// The page has no picture.
    Placeholder,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Page(a), Self::Page(b)) => Arc::ptr_eq(a, b),
            (Self::Placeholder, Self::Placeholder) => true,
            _ => false,
        }
    }
}

/// How long pictures take to change.
#[derive(Clone, Copy)]
pub(super) struct PictureTiming {
    pub(super) fade: Duration,
    /// How long the last tab's picture may stand in.
    pub(super) wait: Duration,
}

struct Fade {
    picture: Picture,
    started: Instant,
    duration: Duration,
}

impl Fade {
    fn progress(&self, at: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        let elapsed = at.saturating_duration_since(self.started);
        (elapsed.as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
    }
}

#[derive(Default)]
pub(super) struct PictureFade {
    shown: Option<Picture>,
    leaving: Option<Fade>,
    /// When the picture shown is another tab's and has to go.
    stale: Option<(Instant, Duration)>,
}

impl PictureFade {
    /// Shows `image`, the one the browser has of the tab so far.
    pub(super) fn show(
        &mut self,
        image: Option<Arc<RenderImage>>,
        another_tab: bool,
        timing: PictureTiming,
    ) {
        let now = Instant::now();
        match (image, &self.shown) {
            (Some(image), _) => self.change(Picture::Page(image), now, timing.fade),
            (None, None) => self.shown = Some(Picture::Placeholder),
            (None, Some(Picture::Page(_))) if another_tab => {
                self.stale
                    .get_or_insert_with(|| (now + timing.wait, timing.fade));
            }
            (None, Some(_)) => {}
        }
    }

    /// Takes the picture off the card, which has no room for one any more.
    pub(super) fn take(&mut self) -> Option<Picture> {
        std::mem::take(self).shown
    }

    fn change(&mut self, picture: Picture, now: Instant, duration: Duration) {
        self.stale = None;
        if self.shown.as_ref() == Some(&picture) {
            return;
        }
        let Some(old) = self.shown.replace(picture) else {
            return;
        };
        let elapsed = match self.leaving.as_ref().map(|fade| fade.progress(now)) {
            // The one that shows most keeps fading, over the new one.
            Some(progress) if progress <= 0.5 => return,
            Some(progress) => duration.mul_f32(1.0 - progress),
            None => Duration::ZERO,
        };
        self.leaving = Some(Fade {
            picture: old,
            started: now.checked_sub(elapsed).unwrap_or(now),
            duration,
        });
    }

    /// Moves on to `now` and returns whether another frame has to follow.
    pub(super) fn advance(&mut self, now: Instant) -> bool {
        if let Some((until, fade)) = self.stale
            && now >= until
        {
            self.change(Picture::Placeholder, now, fade);
        }
        if self
            .leaving
            .as_ref()
            .is_some_and(|fade| fade.progress(now) >= 1.0)
        {
            self.leaving = None;
        }
        self.leaving.is_some() || self.stale.is_some()
    }

    /// The pictures to draw, from the bottom up, each with its opacity.
    pub(super) fn layers(&self, now: Instant) -> impl Iterator<Item = (&Picture, f32)> {
        let leaving = self
            .leaving
            .as_ref()
            .map(|fade| (&fade.picture, 1.0 - fade.progress(now)));
        self.shown
            .as_ref()
            .map(|picture| (picture, 1.0))
            .into_iter()
            .chain(leaving)
    }
}

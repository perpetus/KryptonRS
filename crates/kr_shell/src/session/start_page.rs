//! What the session keeps for the new tab page.

use gpui::{App, Entity, prelude::*};
use kr_core::{
    core::geometry::Rect,
    state::store::{Changes, Dirty},
};

use super::{ShellSession, has_any_dirty};
use crate::{
    DirtySignal,
    chrome::{
        backdrop::{retain_backdrop_surface, sync_backdrop_surface},
        gradient_renderer::GradientSurface,
    },
};

pub(super) struct SessionStartPage {
    signal: Entity<DirtySignal>,
    /// The gradient of the Space behind the page.
    pub(super) backdrop: Entity<GradientSurface>,
    shown: bool,
}

impl SessionStartPage {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            signal: cx.new(|_| DirtySignal),
            backdrop: cx.new(|_| GradientSurface::new()),
            shown: false,
        }
    }
}

impl ShellSession {
    /// Changes that reach the new tab page, and its coming and going.
    #[must_use]
    pub fn start_page_signal(&self) -> Entity<DirtySignal> {
        self.start_page.signal.clone()
    }

    /// Where the new tab page covers the page, in window client DIPs. Empty
    /// while the active tab shows something else.
    #[must_use]
    pub fn start_page_region(&self) -> Rect {
        if self.store.draws_start_page() {
            self.layout.card
        } else {
            Rect::default()
        }
    }

    /// Draws the gradient for the page's place. A hidden page keeps its picture,
    /// so that the next new tab has one at once.
    pub(super) fn sync_start_page_backdrop(&self, cx: &mut App) {
        let gradient = self.active_gradient(cx);
        let state = self.window_state();
        let scale = state.scale_factor.max(1.0);
        let high_contrast = self.resolved_theme(cx).system.high_contrast;
        let region = self.start_page_region();
        let backdrop = &self.start_page.backdrop;
        if region.is_empty() {
            retain_backdrop_surface(backdrop, gradient, scale, high_contrast, cx);
        } else {
            sync_backdrop_surface(
                backdrop,
                gradient,
                state.client,
                region,
                scale,
                high_contrast,
                cx,
            );
        }
    }

    /// Redraws the bars that float over the page: they draw what is under them.
    pub(super) fn cover_moved(&self, cx: &mut App) {
        for signal in [&self.sidebar_signal, &self.toolbar_signal] {
            signal.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn notify_start_page(&mut self, changes: Changes, cx: &mut App) {
        let shown = self.store.draws_start_page();
        let turned = std::mem::replace(&mut self.start_page.shown, shown) != shown;
        if turned {
            self.sync_start_page_backdrop(cx);
            self.cover_moved(cx);
        }
        if turned
            || shown
                && has_any_dirty(
                    changes,
                    &[
                        Dirty::ActiveTab,
                        Dirty::CommandBar,
                        Dirty::Agent,
                        Dirty::Actions,
                        Dirty::Images,
                        Dirty::Theme,
                        Dirty::Text,
                        Dirty::Window,
                        Dirty::Layout,
                        Dirty::Settings,
                    ],
                )
        {
            self.start_page.signal.update(cx, |_, cx| cx.notify());
        }
    }
}

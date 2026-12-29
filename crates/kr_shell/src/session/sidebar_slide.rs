//! The sidebar on its way in and out of the window.
//!
//! The page takes its new size once, right away. A sidebar that leaves keeps
//! the layout it had and slides out over the page; a docked one slides into the
//! strip that the page has given up. The auto-hiding sidebar always slides. The
//! docked one does after a click on its button, while the keyboard, menus and
//! settings switch it at once.

use std::time::{Duration, Instant};

use gpui::{Context, Task};
use kr_core::{
    layout::shell_layout::ShellLayout,
    model::window::{WindowFlag, WindowState},
};

use super::ShellSession;
use crate::ChromeSurface;

/// How long the browser may take to answer a click with a new layout.
const CLICK_ANSWER: Duration = Duration::from_secs(1);
/// What a slide may take beyond its duration before the sidebar is put away
/// regardless. A window without frames can't report the end.
const END_SLACK: Duration = Duration::from_millis(150);

/// Which of its windows the sidebar is in.
const fn surface(layout: &ShellLayout) -> Option<ChromeSurface> {
    match (layout.sidebar_visible, layout.sidebar_overlays) {
        (false, _) => None,
        (true, false) => Some(ChromeSurface::Sidebar),
        (true, true) => Some(ChromeSurface::SidebarReveal),
    }
}

struct Leaving {
    layout: ShellLayout,
    surface: ChromeSurface,
    _end: Task<()>,
}

#[derive(Default)]
pub(super) struct SidebarSlide {
    clicked: Option<Instant>,
    leaving: Option<Leaving>,
    docks: bool,
}

impl ShellSession {
    /// Notes a click that shows or hides the docked sidebar, which then slides.
    pub(crate) fn note_sidebar_click(&mut self) {
        self.sidebar_slide.clicked = Some(Instant::now());
    }

    /// The layout the sidebar is drawn with. One that leaves keeps what it had.
    #[must_use]
    pub fn sidebar_layout(&self) -> ShellLayout {
        self.sidebar_slide
            .leaving
            .as_ref()
            .map_or(self.layout, |leaving| leaving.layout)
    }

    /// The surface with the sidebar that is on its way out.
    #[must_use]
    pub fn sidebar_leaving(&self) -> Option<ChromeSurface> {
        self.sidebar_slide
            .leaving
            .as_ref()
            .map(|leaving| leaving.surface)
    }

    /// Whether the docked sidebar comes in with a slide.
    pub(crate) const fn sidebar_docks(&self) -> bool {
        self.sidebar_slide.docks
    }

    /// Follows a new layout, before anything is drawn with it.
    pub(super) fn follow_sidebar(
        &mut self,
        prev: &ShellLayout,
        next: &ShellLayout,
        animate: bool,
        cx: &Context<Self>,
    ) {
        let (from, to) = (surface(prev), surface(next));
        if from == to {
            return;
        }
        let docked = Some(ChromeSurface::Sidebar);
        let clicked = (from == docked || to == docked)
            && self
                .sidebar_slide
                .clicked
                .take()
                .is_some_and(|clicked| clicked.elapsed() < CLICK_ANSWER);
        let animate = animate
            && self.presented
            && !fullscreen(&self.store.window().window)
            && prev.tabs == next.tabs;
        self.sidebar_slide.docks = animate && clicked && from.is_none();
        self.sidebar_slide.leaving = from
            .filter(|&from| animate && to.is_none() && (clicked || Some(from) != docked))
            .map(|surface| {
                let theme = self.resolved_theme(cx);
                let end = theme.duration(theme.motion.compact_ms) + END_SLACK;
                Leaving {
                    layout: *prev,
                    surface,
                    _end: cx.spawn(async move |session, cx| {
                        cx.background_executor().timer(end).await;
                        let _closed = session.update(cx, Self::put_sidebar_away);
                    }),
                }
            });
    }

    /// The sidebar has left the window, so what was kept for it goes.
    pub(crate) fn put_sidebar_away(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_slide.leaving.take().is_none() {
            return;
        }
        self.sync_theme_ink_and_backdrops(cx);
        self.sidebar_signal.update(cx, |_, cx| cx.notify());
        cx.notify();
    }
}

fn fullscreen(window: &WindowState) -> bool {
    window.flags.has(WindowFlag::Fullscreen) || window.flags.has(WindowFlag::TabFullscreen)
}

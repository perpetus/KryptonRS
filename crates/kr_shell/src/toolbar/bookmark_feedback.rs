//! Feedback for the host's confirmed bookmark state.

use std::{cell::Cell, time::Instant};

use gpui::{AnyElement, IntoElement as _, Window, point, scaled};
use kr_core::{core::ids::TabId, model::actions::ActionKind};
use kr_ui::{ActiveTheme as _, tokens::motion::BOOKMARK_PULSE_MS};

use crate::ShellSession;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct BookmarkContext {
    tab: TabId,
    interaction: u64,
}

impl BookmarkContext {
    pub(super) fn read(session: &ShellSession) -> Option<Self> {
        let store = session.store();
        Some(Self {
            tab: store.multi_page().presented_tab(store.tabs().active())?,
            interaction: session.input_generation(),
        })
    }
}

pub(super) fn is_bookmark(kind: ActionKind, glyph: &str) -> bool {
    // The generic page action has no command subtype. The outline and
    // filled star are the bookmark glyphs in the host's action contract.
    kind == ActionKind::Page && matches!(glyph, "\u{e734}" | "\u{e735}")
}

#[derive(Default)]
pub(super) struct BookmarkFeedback {
    pending: Cell<Option<BookmarkContext>>,
    pulse: Cell<Option<(BookmarkContext, Instant)>>,
}

impl BookmarkFeedback {
    pub(super) fn arm(&self, context: BookmarkContext) {
        self.pending.set(Some(context));
        self.pulse.set(None);
    }

    pub(super) fn paint(
        &self,
        child: AnyElement,
        context: Option<BookmarkContext>,
        active: bool,
        window: &Window,
        cx: &gpui::App,
    ) -> AnyElement {
        let pending = self.pending.get();
        if pending != context || active {
            self.pending.set(None);
        }
        let Some(context) = context.filter(|_| active && cx.theme().animations_enabled(cx)) else {
            self.pulse.set(None);
            return child;
        };
        if pending == Some(context) {
            self.pulse.set(Some((context, Instant::now())));
        }
        let Some((_, started)) = self.pulse.get().filter(|(owner, _)| *owner == context) else {
            self.pulse.set(None);
            return child;
        };
        let duration = cx.theme().duration(BOOKMARK_PULSE_MS);
        if duration.is_zero() || started.elapsed() >= duration {
            self.pulse.set(None);
            return child;
        }
        let phase = started.elapsed().as_secs_f32() / duration.as_secs_f32();
        let scale = 1.0 + 0.12 * (core::f32::consts::PI * phase).sin().powi(2);
        window.request_animation_frame();
        scaled(child, scale, point(0.5, 0.5)).into_any_element()
    }
}

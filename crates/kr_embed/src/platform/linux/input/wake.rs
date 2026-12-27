//! Work that waits for the current native callback to unwind.

use std::{cell::Cell, time::Duration};

use crate::{platform::backend::NativeWindow, registry::ShellId};

use super::{presented, runtime};

const DRAIN_RETRY: Duration = Duration::from_millis(50);

thread_local! {
    static DRAIN_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// One queued event for a shell.
#[derive(Clone, Copy)]
pub(crate) enum FrameWake {
    Hover,
    FocusReturn,
}

impl FrameWake {
    pub(crate) fn hover(_frame: NativeWindow) -> Option<Self> {
        Some(Self::Hover)
    }

    pub(crate) fn focus_return(_frame: NativeWindow) -> Option<Self> {
        Some(Self::FocusReturn)
    }

    pub(crate) fn post(self, id: ShellId) -> bool {
        runtime::post(move || self.deliver(id))
    }

    fn deliver(self, id: ShellId) {
        // Leaving the screen has already dropped what was queued.
        let Some(owner) = presented(id) else {
            return;
        };
        match self {
            Self::Hover => {
                owner.hover_refresh_queued.set(false);
                owner.refresh_composing();
                crate::shell::chrome::trigger_hover_refresh(id);
            }
            Self::FocusReturn => {
                owner.finish_focus_return();
                // The browser may have called back while it took the keyboard.
                if let Some(app) = runtime::attached_app() {
                    crate::reentrancy::flush_if_pending(&app);
                }
            }
        }
    }
}

pub(crate) fn clear_drain_wake() {
    DRAIN_PENDING.set(false);
}

/// Queues one drain of the deferred tasks, unless one is queued already.
pub(crate) fn post_drain_wake(_owner: Option<ShellId>) {
    if !DRAIN_PENDING.replace(true) && !runtime::post(drain) {
        DRAIN_PENDING.set(false);
    }
}

/// Tries again shortly when a nested loop still holds the application.
pub(crate) fn arm_drain_timer(_frame: NativeWindow) {
    if !DRAIN_PENDING.replace(true) && !runtime::post_after(DRAIN_RETRY, drain) {
        DRAIN_PENDING.set(false);
    }
}

fn drain() {
    DRAIN_PENDING.set(false);
    if let Some(app) = runtime::attached_app() {
        crate::reentrancy::flush_from_wake(&app, NativeWindow::default());
    }
}

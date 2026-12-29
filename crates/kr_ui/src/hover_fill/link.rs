//! Whether the pointer is over a fill, for the fill and what fades with it.

use std::{cell::Cell, rc::Rc};

use gpui::{App, ElementId, EntityId, Hitbox, Window};

/// Shares a row's pointer with a button in the row that shows only then.
#[derive(Clone, Default)]
pub struct HoverLink(pub(super) Rc<Pointer>);

impl HoverLink {
    /// The link the caller holds under `key` from frame to frame.
    #[must_use]
    pub fn keyed(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Self {
        window
            .use_keyed_state(key, cx, |_, _| Self::default())
            .read(cx)
            .clone()
    }

    pub(crate) fn over(&self) -> bool {
        self.0.over()
    }

    /// Redraws `view` when the pointer comes or goes.
    pub(crate) fn watch(&self, view: EntityId) {
        self.0.watcher.set(Some(view));
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Where the pointer is, as the last frame or a later event found it.
#[derive(Default)]
pub(super) struct Pointer {
    over: Cell<bool>,
    /// The pointer left the window, which still knows its last position.
    away: Cell<bool>,
    watcher: Cell<Option<EntityId>>,
}

impl Pointer {
    pub(super) fn over(&self) -> bool {
        self.over.get()
    }

    /// Looks where the pointer is as the fill is painted: content can also move
    /// under a still pointer. A change shows with the next frame.
    pub(super) fn painted(&self, hitbox: &Hitbox, view: EntityId, window: &Window, cx: &App) {
        let over = !self.away.get()
            && !window.last_input_was_touch()
            && !cx.has_active_drag()
            && hitbox.is_hovered(window);
        if self.over.replace(over) != over {
            let watcher = self.watcher.get();
            window.on_next_frame(move |_, cx| {
                cx.notify(view);
                if let Some(watcher) = watcher {
                    cx.notify(watcher);
                }
            });
        }
    }

    pub(super) fn moved(&self, hitbox: &Hitbox, view: EntityId, window: &Window, cx: &mut App) {
        self.away.set(false);
        self.set(!cx.has_active_drag() && hitbox.is_hovered(window), view, cx);
    }

    pub(super) fn left_window(&self, view: EntityId, cx: &mut App) {
        self.away.set(true);
        self.set(false, view, cx);
    }

    fn set(&self, over: bool, view: EntityId, cx: &mut App) {
        if self.over.replace(over) != over {
            cx.notify(view);
            if let Some(watcher) = self.watcher.get() {
                cx.notify(watcher);
            }
        }
    }
}

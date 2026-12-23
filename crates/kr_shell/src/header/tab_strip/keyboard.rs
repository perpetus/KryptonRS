//! Keyboard focus in the horizontal strip: one Tab stop, with the left and
//! right arrows inside it (`TabList::FocusNative`, `tab_list.cpp:35`).

use gpui::{App, Context, FocusHandle, KeyDownEvent, Window};
use kr_core::core::ids::TabId;

use super::HorizontalTabStrip;
use crate::{
    ShellSession,
    chrome::roving_focus::{RovingFocus, RovingStep},
    sidebar::{
        row_keys::{asks_for_menu, key_rows, open_row_menu, presented_tab, slot_bounds},
        tab_drag::DragSlotKey,
    },
};

/// Which tab or folder chip the keyboard is on.
pub(super) struct StripKeys(RovingFocus<DragSlotKey>);

impl StripKeys {
    pub(super) fn new(cx: &App) -> Self {
        Self(RovingFocus::new(cx))
    }

    pub(super) const fn handle(&self) -> &FocusHandle {
        self.0.handle()
    }
}

impl HorizontalTabStrip {
    /// The tab or chip that Tab reaches.
    pub(super) fn key_stop(&self, session: &ShellSession, window: &Window) -> Option<DragSlotKey> {
        self.keys.0.stop(
            key_rows(&self.displayed_rows, session),
            presented_tab(session).map(DragSlotKey::Tab),
            window,
        )
    }

    /// Gives the keyboard to `tab`, or to the strip when there is none.
    pub(crate) fn focus_tab(
        &mut self,
        tab: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        let row = match tab.map(DragSlotKey::Tab) {
            Some(tab) => key_rows(&self.displayed_rows, model).find(|key| *key == tab),
            None => self.key_stop(model, window),
        };
        if let Some(row) = row {
            self.keys.0.focus(row, window, cx);
            cx.notify();
        }
    }

    pub(super) fn on_strip_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.keys.0.is_focused(window) {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let focused = self.key_stop(session.read(cx), window);
        if asks_for_menu(&event.keystroke) {
            let bounds = self
                .drag
                .recorder
                .borrow_mut()
                .measured_slots(&self.displayed_rows, None)
                .iter()
                .find(|slot| Some(slot.key) == focused)
                .map(|slot| (slot.key, slot_bounds(slot.bounds)));
            if let Some((key, bounds)) = bounds {
                cx.stop_propagation();
                cx.defer(move |cx| {
                    session.update(cx, |session, cx| {
                        open_row_menu(session, key, false, bounds, cx);
                    });
                });
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(step) = RovingStep::horizontal(&event.keystroke.key) else {
            return;
        };
        cx.stop_propagation();
        let rows: Vec<_> = key_rows(&self.displayed_rows, session.read(cx)).collect();
        if self.keys.0.step(&rows, focused, step).is_some() {
            cx.notify();
        }
    }
}

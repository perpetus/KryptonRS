//! Keyboard focus in the tab list and the Essentials grid. Each is one Tab
//! stop with arrow keys inside, as in a system list (`TabList::FocusNative`,
//! `tab_list.cpp:35`).

use gpui::{App, Context, FocusHandle, KeyDownEvent, ScrollStrategy, Window};
use kr_core::core::ids::TabId;
use kr_ui::ActiveTheme as _;

use super::SidebarChrome;
use crate::{
    ShellSession,
    chrome::roving_focus::{RovingFocus, RovingStep},
    sidebar::{
        row_keys::{asks_for_menu, key_rows, open_row_menu, presented_tab, slot_bounds},
        tab_drag::DragSlotKey,
    },
};

/// Which row and which Essential the keyboard is on.
pub(super) struct ListKeys {
    rows: RovingFocus<DragSlotKey>,
    tiles: RovingFocus<TabId>,
}

impl ListKeys {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            rows: RovingFocus::new(cx),
            tiles: RovingFocus::new(cx),
        }
    }

    pub(super) const fn row_handle(&self) -> &FocusHandle {
        self.rows.handle()
    }

    pub(super) const fn tile_handle(&self) -> &FocusHandle {
        self.tiles.handle()
    }
}

impl SidebarChrome {
    /// The row that Tab reaches.
    pub(super) fn row_stop(&self, session: &ShellSession, window: &Window) -> Option<DragSlotKey> {
        let active = presented_tab(session).map(DragSlotKey::Tab);
        self.list_keys
            .rows
            .stop(key_rows(&self.displayed_rows, session), active, window)
    }

    /// The Essential that Tab reaches.
    pub(super) fn tile_stop(&self, session: &ShellSession, window: &Window) -> Option<TabId> {
        self.list_keys.tiles.stop(
            self.favorite_ids.iter().copied(),
            presented_tab(session),
            window,
        )
    }

    /// Gives the keyboard to `tab`, or to the list when there is none.
    pub(crate) fn focus_tab(
        &mut self,
        tab: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        if let Some(tab) = tab
            && self.favorite_ids.contains(&tab)
        {
            self.list_keys.tiles.focus(tab, window, cx);
            cx.notify();
            return;
        }
        let row = match tab {
            Some(tab) => {
                let model = session.read(cx);
                key_rows(&self.displayed_rows, model).find(|key| *key == DragSlotKey::Tab(tab))
            }
            None => self.row_stop(session.read(cx), window),
        };
        if let Some(row) = row {
            self.list_keys.rows.focus(row, window, cx);
            self.show_row(row);
        } else if let Some(tab) = tab {
            // A split tab's row still comes into view.
            self.show_row(DragSlotKey::Tab(tab));
        }
        cx.notify();
    }

    pub(super) fn show_row(&self, key: DragSlotKey) {
        if let Some(index) = self
            .displayed_rows
            .iter()
            .position(|row| row.slot_key() == key)
        {
            self.list_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn on_list_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.list_keys.rows.is_focused(window) {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let focused = self.row_stop(session.read(cx), window);
        if asks_for_menu(&event.keystroke) {
            if let Some(key) = focused {
                cx.stop_propagation();
                self.open_row_menu(key, cx);
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(step) = RovingStep::vertical(&event.keystroke.key) else {
            return;
        };
        cx.stop_propagation();
        let rows: Vec<_> = key_rows(&self.displayed_rows, session.read(cx)).collect();
        if let Some(row) = self.list_keys.rows.step(&rows, focused, step) {
            self.show_row(row);
            cx.notify();
        }
    }

    fn open_row_menu(&self, key: DragSlotKey, cx: &mut Context<Self>) {
        let scroll = self.list_scroll.0.borrow().base_handle.clone();
        let bounds = self
            .drag
            .recorder
            .borrow_mut()
            .measured_slots(&self.displayed_rows, Some(&scroll))
            .iter()
            .find(|slot| slot.key == key)
            .map(|slot| slot_bounds(slot.bounds));
        let Some(bounds) = bounds else {
            return;
        };
        self.with_session(cx, |session, cx| {
            open_row_menu(session, key, true, bounds, cx);
        });
    }

    pub(super) fn on_tiles_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.list_keys.tiles.is_focused(window) {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let focused = self.tile_stop(session.read(cx), window);
        if asks_for_menu(&event.keystroke) {
            let bounds =
                focused.and_then(|id| Some((id, self.favorites.tile_bounds(id, cx.theme())?)));
            if let Some((id, bounds)) = bounds {
                cx.stop_propagation();
                self.with_session(cx, |session, cx| {
                    open_row_menu(session, DragSlotKey::Tab(id), true, bounds, cx);
                });
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(step) = RovingStep::grid(&event.keystroke.key, self.favorites.columns()) else {
            return;
        };
        cx.stop_propagation();
        if self
            .list_keys
            .tiles
            .step(&self.favorite_ids, focused, step)
            .is_some()
        {
            cx.notify();
        }
    }
}

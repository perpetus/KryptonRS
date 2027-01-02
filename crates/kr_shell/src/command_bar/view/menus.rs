//! The menus of the bar's buttons. One is open at a time.

use std::{cell::Cell, rc::Rc};

use gpui::{App, Bounds, Context, Entity, Focusable as _, Pixels, Window, WindowHandle};

use super::CommandBarView;
use crate::{
    ShellSession,
    chrome::tooltip::tooltip_dismiss,
    command_bar::bar_menu::{
        BarMenu, BarMenuKind, BarMenuView, Closed, MenuContent, MenuOwner, apply_choice,
    },
};

impl CommandBarView {
    pub(super) fn menu_open(&self, kind: BarMenuKind) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.kind == kind)
    }

    /// Opens a menu at its button, or closes the one that is open there.
    pub(super) fn toggle_menu(
        &mut self,
        kind: BarMenuKind,
        place: (Bounds<Pixels>, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
        content: impl FnOnce(&Entity<ShellSession>, &mut App) -> Option<MenuContent>,
    ) {
        if self.menu_open(kind) {
            self.close_menu(cx);
            return;
        }
        if self.hidden || self.composing(window, cx) || !window.is_window_active() {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let Some(content) = content(&session, cx) else {
            return;
        };
        self.close_menu(cx);
        tooltip_dismiss(cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        self.menu = Some(BarMenu::open(kind, content, &session, place, window, cx));
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            menu.close(cx);
            cx.notify();
        }
    }
}

impl MenuOwner for CommandBarView {
    fn keep_menu(&mut self, open: &Rc<Cell<bool>>, popup: WindowHandle<BarMenuView>) -> bool {
        let menu = self.menu.as_mut().filter(|menu| menu.is(open));
        menu.map(|menu| menu.set_popup(popup)).is_some()
    }

    fn menu_closed(
        &mut self,
        open: &Rc<Cell<bool>>,
        closed: Closed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.take_if(|menu| menu.is(open)).is_none() || self.hidden {
            return;
        }
        cx.notify();
        if closed == Closed::Deactivated && cx.active_window() != Some(window.window_handle()) {
            // This window was not the active one, so it saw nothing of that.
            self.request_dismiss(cx);
            return;
        }
        self.field().focus_handle(cx).focus(window, cx);
        if let Closed::Chosen(choice) = closed
            && let Some(session) = self.session.upgrade()
        {
            session.update(cx, |session, cx| apply_choice(session, &choice, cx));
        }
    }
}

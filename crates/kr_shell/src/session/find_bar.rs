//! The bar that searches the page, and what the user does in it.

use std::rc::Rc;

use gpui::{App, Context, prelude::*};
use kr_core::{
    model::find_bar::{FindAction, FindBar},
    state::{
        find_bar::FindHistory,
        store::{Changes, Dirty},
    },
};

use super::{ShellSession, has_any_dirty};
use crate::{DirtySignal, find_bar::FindBarHost};

/// The bar exists only once the window has searched a page.
#[derive(Default)]
pub(super) struct SessionFindBar {
    open: Option<(gpui::Entity<DirtySignal>, gpui::Entity<FindBarHost>)>,
}

impl ShellSession {
    /// Opens the find bar, or updates the open one.
    pub fn show_find_bar(&mut self, bar: FindBar, cx: &mut Context<Self>) {
        self.ensure_find_bar(cx);
        let changes = self.store.show_find_bar(bar);
        self.apply_changes(changes, cx);
    }

    /// Closes the bar once the browser has ended the search.
    pub fn hide_find_bar(&mut self, cx: &mut Context<Self>) {
        let changes = self.store.hide_find_bar();
        self.apply_changes(changes, cx);
    }

    /// Tells the browser what the user did in the open bar. The browser then
    /// closes the bar or publishes it again.
    pub(crate) fn act_on_find(&mut self, action: FindAction, cx: &mut Context<Self>) {
        // A bar that closes still gives up the keyboard.
        if self.store.find_bar().open().is_none() && action != FindAction::Focus(false) {
            return;
        }
        let changes = self.store.use_find_bar(&action);
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.find_action(action, cx));
    }

    pub(crate) const fn find_history(&mut self) -> &mut FindHistory {
        self.store.find_history()
    }

    /// Redraws the bar after a change that reaches it.
    pub(super) fn notify_find_bar(&self, changes: Changes, cx: &mut App) {
        let Some((signal, _)) = &self.find_bar.open else {
            return;
        };
        if changes.has(Dirty::FindBar)
            || (self.store.find_bar().open().is_some()
                && has_any_dirty(
                    changes,
                    &[Dirty::Theme, Dirty::Text, Dirty::Window, Dirty::Layout],
                ))
        {
            signal.update(cx, |_, cx| cx.notify());
        }
    }

    fn ensure_find_bar(&mut self, cx: &mut Context<Self>) {
        if self.find_bar.open.is_some() {
            return;
        }
        let signal = cx.new(|_| DirtySignal);
        let session = cx.weak_entity();
        let host = Rc::clone(&self.host);
        let bar = cx.new(|cx| FindBarHost::new(session, host, &signal, cx));
        let release = bar.clone();
        cx.on_release(move |_: &mut Self, cx| release.update(cx, |host, cx| host.destroy(cx)))
            .detach();
        self.find_bar.open = Some((signal, bar));
    }
}

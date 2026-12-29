//! The browser's messages and questions, and what the user answers.

use std::rc::Rc;

use gpui::{App, Context, prelude::*};
use kr_core::{
    core::ids::DialogId,
    model::{
        browser_dialog::{BrowserDialog, DialogAction},
        dialog_style::DialogStyle,
    },
    state::store::{Changes, Dirty},
};

use super::{ShellSession, has_any_dirty};
use crate::{DirtySignal, browser_dialog::BrowserDialogHost};

/// Everything here exists only once the browser shows its first dialog.
#[derive(Default)]
pub(super) struct SessionDialogs {
    open: Option<(gpui::Entity<DirtySignal>, gpui::Entity<BrowserDialogHost>)>,
    /// What the browser last heard about the interface's dialogs.
    style: Option<DialogStyle>,
}

impl ShellSession {
    /// Opens one of the browser's dialogs, or updates the open one.
    pub fn show_dialog(&mut self, dialog: BrowserDialog, cx: &mut Context<Self>) {
        self.ensure_dialog_host(cx);
        let update = self.store.show_dialog(dialog);
        self.apply_menu_update(update, cx);
    }

    /// Closes a dialog that the browser has closed or answered.
    pub fn dismiss_dialog(&mut self, id: DialogId, cx: &mut Context<Self>) {
        let changes = self.store.dismiss_dialog(id);
        self.apply_changes(changes, cx);
    }

    /// Tells the browser what the user did in an open dialog. The browser then
    /// closes the dialog or publishes it again.
    pub(crate) fn act_on_dialog(
        &mut self,
        id: DialogId,
        action: DialogAction,
        cx: &mut Context<Self>,
    ) {
        if self.store.dialogs().find(id).is_none() {
            return;
        }
        let changes = self.store.enter_dialog_value(id, &action);
        let enters = matches!(
            action,
            DialogAction::SetChecked { .. }
                | DialogAction::Select { .. }
                | DialogAction::SetText { .. }
        );
        if enters && changes == Changes::EMPTY {
            return;
        }
        if action == DialogAction::Unavailable {
            let changes = self.store.dismiss_dialog(id);
            self.apply_changes(changes, cx);
        }
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.dialog_action(id, action, cx));
    }

    /// Redraws the open dialogs after a change that reaches them.
    pub(super) fn notify_dialogs(&self, changes: Changes, cx: &mut App) {
        let Some((signal, _)) = &self.dialogs.open else {
            return;
        };
        if changes.has(Dirty::Dialogs)
            || (!self.store.dialogs().is_empty()
                && has_any_dirty(
                    changes,
                    &[
                        Dirty::Theme,
                        Dirty::Text,
                        Dirty::Images,
                        // A dialog over the window follows its size.
                        Dirty::Window,
                        Dirty::Layout,
                    ],
                ))
        {
            signal.update(cx, |_, cx| cx.notify());
        }
    }

    /// Gives the browser the look of these dialogs, for the ones it draws.
    pub(super) fn publish_dialog_style(&mut self, cx: &mut Context<Self>) {
        let style = crate::browser_dialog::dialog_style(self.resolved_theme(cx));
        if self.dialogs.style == Some(style) {
            return;
        }
        self.dialogs.style = Some(style);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.dialog_style_changed(&style, cx));
    }

    fn ensure_dialog_host(&mut self, cx: &mut Context<Self>) {
        if self.dialogs.open.is_some() {
            return;
        }
        let signal = cx.new(|_| DirtySignal);
        let session = cx.weak_entity();
        let host = Rc::clone(&self.host);
        let dialogs = cx.new(|cx| BrowserDialogHost::new(session, host, &signal, cx));
        let release = dialogs.clone();
        cx.on_release(move |_: &mut Self, cx| release.update(cx, |host, cx| host.destroy(cx)))
            .detach();
        self.dialogs.open = Some((signal, dialogs));
    }
}

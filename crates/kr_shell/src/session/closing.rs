//! What the browser is told about open surfaces when a window hides or closes.

use std::rc::Rc;

use gpui::Context;
use kr_core::model::{boost::BoostEdit, browser_tools::PermissionDecision};

use super::ShellSession;

impl ShellSession {
    /// Ends the surfaces the browser is still answering, so it drops their
    /// requests (`Shell::SetPresented`).
    pub(super) fn end_browser_requests(&mut self, cx: &mut Context<Self>) {
        self.dismiss_address(cx);
        self.dismiss_tab_switcher(cx);
        self.dismiss_tab_preview(true, cx);
        if self.store.settings().open {
            self.close_settings(cx);
        }
    }

    /// Closes everything before the browser destroys this window's shell
    /// (`Shell::~Shell`). Never moves focus: the window is going away. Setup
    /// reports itself, since it can end without the app being available.
    pub fn close_for_destroy(&mut self, cx: &mut Context<Self>) {
        // Hiding would keep the draft; a closing window drops it.
        self.cancel_boost_editor(cx);
        let setup_shows_privacy =
            self.store.onboarding().open && self.store.privacy_features().visible;
        if setup_shows_privacy {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.privacy_features_visibility_changed(false, cx));
        }
        self.dismiss_task_manager(cx);
        self.dismiss_site_permissions(cx);
        self.refuse_permission_prompt(cx);
        let _menus = self.set_presented(false, cx);
    }

    fn cancel_boost_editor(&mut self, cx: &mut Context<Self>) {
        let editor = self.store.boost_editor();
        if !editor.open {
            return;
        }
        let value = editor.draft.clone();
        let changes = self
            .store
            .apply_boost_edit(BoostEdit::Cancel, value.clone());
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if !browser.edit_boost(BoostEdit::Cancel, &value, cx) {
                log::info!(target: "krypton_ui::popup_lifecycle",
                    "boost: the browser had already dropped draft {}", value.serial
                );
            }
        });
    }

    fn refuse_permission_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.store.permissions().prompt().map(|prompt| prompt.id) else {
            return;
        };
        self.dismiss_permission_prompt(request, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.respond_to_permission_prompt(request, PermissionDecision::Dismiss, cx);
        });
    }
}

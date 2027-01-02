//! The look that the interface draws its controls in.

use std::{rc::Rc, sync::LazyLock};

use gpui::Context;
use kr_core::model::look::{InterfaceLook, ResolvedLook};

use super::ShellSession;

/// The look that matches the desktop this process runs on.
pub(crate) fn desktop_look() -> ResolvedLook {
    static LINUX: LazyLock<ResolvedLook> = LazyLock::new(|| {
        ResolvedLook::of_linux_desktop(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
    });
    if cfg!(target_os = "windows") {
        ResolvedLook::Windows
    } else if cfg!(target_os = "macos") {
        ResolvedLook::MacOs
    } else {
        *LINUX
    }
}

impl ShellSession {
    /// Asks the browser to store `look` for the profile. Its answer changes
    /// what every window draws.
    pub fn choose_look(&self, look: InterfaceLook, cx: &mut Context<Self>) {
        if let Some(profile) = self.plugin_profile().cloned() {
            profile.update(cx, |profile, cx| profile.set_selected_look(None, cx));
        }
        let settings = self.store.settings();
        if !settings.look_editable || settings.look_choice() == look {
            return;
        }
        let themes = settings.interface_themes().to_owned();
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_interface_theme(look, &themes, cx));
    }

    /// Draws the look the profile chose.
    pub fn set_look_choice(&mut self, look: InterfaceLook, cx: &mut Context<Self>) {
        let changes = self.store.set_look_choice(look);
        if !changes.is_empty() {
            self.sync_window_theme(cx);
            self.apply_changes(changes, cx);
        }
    }
}

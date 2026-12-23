//! The New Tab button's container picker, and the default container of a Space
//! the browser is still creating.

use std::rc::Rc;

use gpui::Context;
use kr_core::{
    core::{geometry::Rect, ids::ProfileId},
    model::{containers::ContainerKey, menu::MenuKind, space::Space},
    presentation::menus::containers::{container_menu, container_menu_choice},
    state::{
        container_follow_up::{ContainerFollowUp, PendingContainerDefault},
        store::MenuUpdate,
    },
};
use kr_i18n::t;

use super::ShellSession;

impl ShellSession {
    /// Shows the current Space's containers at `anchor`. Returns `None` when
    /// there is nothing to pick.
    pub(super) fn show_container_menu(
        &mut self,
        anchor: Rect,
        cx: &mut Context<Self>,
    ) -> Option<MenuUpdate> {
        if !self.browser.can_open_container_tab() {
            return None;
        }
        let space = self.store.workspaces().active()?;
        let profile = self.store.container_profile(Some(space))?;
        let catalog = self.store.containers().catalog(profile)?;
        let tree = container_menu(catalog, |name| {
            t!("containers-container-new-tab-in", name = name).to_string()
        })?;
        if self.local_folder_menu.is_some() {
            self.dismiss_folder_menu(None, cx);
        }
        let update = self
            .store
            .open_local_menu(MenuKind::NewTabContainers, anchor, tree);
        self.apply_menu_update(update, cx);
        Some(update)
    }

    /// Opens a tab in the picked container, once the menu has closed.
    pub(super) fn open_container_tab(&self, command_id: i32, cx: &mut Context<Self>) {
        let Some(space) = self.store.workspaces().active() else {
            return;
        };
        let Some(profile) = self.store.container_profile(Some(space)) else {
            return;
        };
        let Some(container) = self
            .store
            .containers()
            .catalog(profile)
            .and_then(|catalog| container_menu_choice(catalog, command_id))
            .map(str::to_owned)
        else {
            return;
        };
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(session) = session.upgrade() else {
                return;
            };
            let session = session.read(cx);
            let store = session.store();
            if !session.presented()
                || store.workspaces().active() != Some(space)
                || store.container_profile(Some(space)) != Some(profile)
                || store.containers().find(profile, &container).is_none()
            {
                return;
            }
            let browser = Rc::clone(session.browser());
            browser.new_tab_in_container(space, profile, &container, cx);
        });
    }

    /// Remembers the container chosen for `draft`, which the browser is about
    /// to create. Call this before asking the browser.
    pub(crate) fn expect_container_default(
        &mut self,
        draft: Space,
        profile: ProfileId,
        container: String,
    ) {
        self.container_default = self
            .store
            .containers()
            .find(profile, &container)
            .is_some()
            .then(|| {
                PendingContainerDefault::new(
                    ContainerKey {
                        profile,
                        id: container,
                    },
                    draft,
                    self.store.workspaces(),
                )
            });
    }

    /// Applies the remembered default once the new Space is ready.
    pub(super) fn reconcile_container_default(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = &mut self.container_default else {
            return;
        };
        let space = match pending.reconcile(self.store.workspaces(), self.store.containers()) {
            ContainerFollowUp::Wait => return,
            ContainerFollowUp::Cancel => {
                self.container_default = None;
                return;
            }
            ContainerFollowUp::Apply(space) => space,
        };
        let Some(pending) = self.container_default.take() else {
            return;
        };
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(session) = session.upgrade() else {
                return;
            };
            let session = session.read(cx);
            if session.store().workspaces().active() != Some(space) {
                return;
            }
            let browser = Rc::clone(session.browser());
            let choice = pending.choice();
            if let Err(error) =
                browser.set_space_default_container(space, choice.profile, &choice.id, cx)
            {
                log::warn!("containers: the new Space kept no default: {error:?}");
            }
        });
    }
}

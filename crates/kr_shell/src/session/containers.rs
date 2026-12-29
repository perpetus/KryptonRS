//! The New Tab button's container picker, and the default container of a Space
//! the browser is still creating.

use std::rc::Rc;

use gpui::Context;
use kr_core::{
    core::{geometry::Rect, ids::ProfileId},
    model::{
        containers::{ContainerChoice, ContainerKey},
        menu::MenuKind,
        settings::SettingsSection,
        space::Space,
    },
    presentation::menus::containers::{
        ContainerMenuAction, ContainerMenuLabels, container_menu, container_menu_action,
    },
    state::{
        container_follow_up::{ContainerFollowUp, PendingContainerDefault},
        store::MenuUpdate,
    },
};
use kr_i18n::t;

use super::ShellSession;
use crate::address::effects::run_open_launcher;

impl ShellSession {
    /// Shows the current Space's containers at `anchor`. Returns `None` when
    /// containers are off.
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
        let labels = ContainerMenuLabels {
            new_tab: t!("sidebar-new-tab").to_string(),
            add: t!("containers-container-add").to_string(),
            manage: t!("containers-container-manage").to_string(),
        };
        let tree = container_menu(catalog, labels)?;
        if self.local_folder_menu.is_some() {
            self.dismiss_folder_menu(None, cx);
        }
        let update = self
            .store
            .open_local_menu(MenuKind::NewTabContainers, anchor, tree);
        self.apply_menu_update(update, cx);
        Some(update)
    }

    /// Runs the picked row of the container menu, once the menu has closed.
    pub(super) fn invoke_container_menu(&self, command_id: i32, cx: &mut Context<Self>) {
        let Some(space) = self.store.workspaces().active() else {
            return;
        };
        let Some(profile) = self.store.container_profile(Some(space)) else {
            return;
        };
        let container = match self
            .store
            .containers()
            .catalog(profile)
            .and_then(|catalog| container_menu_action(catalog, command_id))
        {
            Some(ContainerMenuAction::Open(container)) => container.to_owned(),
            Some(ContainerMenuAction::Add) => return Self::manage_containers(true, cx),
            Some(ContainerMenuAction::Manage) => return Self::manage_containers(false, cx),
            None => return,
        };
        let choice = ContainerChoice {
            space,
            container: ContainerKey {
                profile,
                id: container,
            },
        };
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| session.open_tab_in(choice, cx)));
        });
    }

    /// Opens a tab in the chosen container the way New Tab opens any other: with
    /// the search bar first, or with the New Tab page.
    fn open_tab_in(&mut self, choice: ContainerChoice, cx: &mut Context<Self>) {
        let ContainerKey { profile, id } = &choice.container;
        let current = self.presented()
            && self.store.workspaces().active() == Some(choice.space)
            && self.store.container_profile(Some(choice.space)) == Some(*profile)
            && (id.is_empty() || self.store.containers().find(*profile, id).is_some());
        if !current {
            return;
        }
        if self.browser.can_choose_container() {
            run_open_launcher(self, Some(choice), cx);
        } else {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.new_tab_in_container(&choice, cx));
        }
    }

    /// Opens Settings on the containers, with the editor for a new one when
    /// `add` is set.
    fn manage_containers(add: bool, cx: &mut Context<Self>) {
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                session.new_container_requested = add;
                if let Err(error) = session.open_settings(Some(SettingsSection::Containers), cx) {
                    session.new_container_requested = false;
                    log::warn!("containers: Settings did not open: {error:?}");
                }
            });
        });
    }

    /// Whether Settings should open the editor for a new container.
    pub(crate) const fn new_container_requested(&self) -> bool {
        self.new_container_requested
    }

    pub(crate) const fn new_container_editor_opened(&mut self) {
        self.new_container_requested = false;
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

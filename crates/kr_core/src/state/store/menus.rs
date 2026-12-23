use std::num::NonZeroU32;

use crate::{
    core::{geometry::Rect, ids::TabId},
    model::menu::{MenuKind, MenuTree, SidebarZone},
    presentation::menus::icons::{resolve_menu_icons, resolve_space_menu_icons},
    state::store::{Changes, Store},
};

/// The interaction that owns a host menu reply and its anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuRequest {
    pub id: NonZeroU32,
    pub kind: MenuKind,
    pub target: u64,
    pub anchor: Rect,
}

/// Effects for the popup consumer and browser after a menu mutation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuUpdate {
    pub changes: Changes,
    pub closed: Option<NonZeroU32>,
    pub request: Option<MenuRequest>,
    pub published: Option<NonZeroU32>,
}

/// The current request and, once the browser answers, its visible tree.
#[derive(Debug)]
pub struct OpenMenu {
    pub request: MenuRequest,
    pub tree: Option<MenuTree>,
    full_context: bool,
    page_navigation_tab: Option<TabId>,
}

#[derive(Debug, Default)]
pub(super) struct Menus {
    serial: u32,
    open: Option<OpenMenu>,
    last_anchor: Rect,
}

impl Menus {
    pub(super) fn retire(&mut self) -> Option<NonZeroU32> {
        self.open.take().map(|open| open.request.id)
    }

    pub(super) fn invalidate_page_navigation(&mut self) {
        if let Some(open) = &mut self.open {
            open.page_navigation_tab = None;
            if let Some(tree) = &mut open.tree {
                tree.page_navigation_safe = false;
            }
        }
    }
}

impl Store {
    /// The menu awaiting a host response or currently being shown.
    #[must_use]
    pub const fn menu(&self) -> Option<&OpenMenu> {
        self.menus.open.as_ref()
    }

    /// Where the latest menu opened, for an editor that one of its rows opens
    /// after the menu closed.
    #[must_use]
    pub const fn last_menu_anchor(&self) -> Rect {
        self.menus.last_anchor
    }

    /// Registers a request before the receiver can synchronously answer it.
    #[must_use]
    pub fn request_menu(
        &mut self,
        kind: MenuKind,
        target: u64,
        anchor: Rect,
        full_context: bool,
    ) -> MenuUpdate {
        let (kind, target) = if kind == MenuKind::Tab {
            (
                kind,
                TabId::from_raw(target)
                    .and_then(|tab| self.multi_page.split_for_tab(tab))
                    .map_or(target, |group| group.active.get()),
            )
        } else if kind == MenuKind::NewTabContainers {
            // Without containers to pick from, the button shows the sidebar's menu.
            (MenuKind::Sidebar, SidebarZone::Tabs as u64)
        } else {
            (kind, target)
        };
        self.begin_menu(kind, target, anchor, full_context)
    }

    /// Opens a menu whose rows need nothing from the browser.
    #[must_use]
    pub fn open_local_menu(&mut self, kind: MenuKind, anchor: Rect, tree: MenuTree) -> MenuUpdate {
        let opened = self.begin_menu(kind, 0, anchor, false);
        let Some(request) = opened.request else {
            return opened;
        };
        let shown = self.show_menu(request.id, tree);
        MenuUpdate {
            changes: opened.changes | shown.changes,
            closed: opened.closed.or(shown.closed),
            request: None,
            published: shown.published,
        }
    }

    fn begin_menu(
        &mut self,
        kind: MenuKind,
        target: u64,
        anchor: Rect,
        full_context: bool,
    ) -> MenuUpdate {
        if !self.presented
            || self.onboarding.open
            || (self.workspace_editor.sidebar_creation.is_some()
                && matches!(
                    kind,
                    MenuKind::Create | MenuKind::Workspaces | MenuKind::Sidebar | MenuKind::Space
                ))
        {
            return MenuUpdate::default();
        }
        let changes = self
            .close_editors(super::appearance_editors::AppearanceDismissalSource::Menu)
            | self.close_address()
            | self.dismiss_preview();
        let closed = self.menus.retire();
        let id = NonZeroU32::new(self.menus.serial.wrapping_add(1)).unwrap_or(NonZeroU32::MIN);
        self.menus.serial = id.get();
        self.menus.last_anchor = anchor;
        let request = MenuRequest {
            id,
            kind,
            target,
            anchor,
        };
        let page_navigation_tab = self.tabs.active().filter(|&tab| {
            kind == MenuKind::Page
                && self.multi_page.presented_tab(Some(tab)) == Some(tab)
                && self.multi_page.split_for_tab(tab).is_none()
        });
        self.menus.open = Some(OpenMenu {
            request,
            tree: None,
            full_context,
            page_navigation_tab,
        });
        MenuUpdate {
            changes,
            closed,
            request: Some(request),
            published: None,
        }
    }

    /// Accepts a browser snapshot only for the current interaction.
    #[must_use]
    pub fn show_menu(&mut self, id: NonZeroU32, mut tree: MenuTree) -> MenuUpdate {
        let changes = self.dismiss_switcher();
        let Some(open) = self
            .menus
            .open
            .as_mut()
            .filter(|open| open.request.id == id)
        else {
            return MenuUpdate {
                changes,
                ..MenuUpdate::default()
            };
        };
        if tree.menus.is_empty()
            || self.command_bar.open
            || self.themes.editor().is_some()
            || self.workspace_editor.open
        {
            return MenuUpdate {
                changes,
                ..self.dismiss_menu(id)
            };
        }
        let MenuRequest { kind, target, .. } = open.request;
        resolve_menu_icons(&mut tree, kind, target);
        if matches!(kind, MenuKind::Space | MenuKind::Workspaces) {
            resolve_space_menu_icons(&mut tree, self.workspaces.spaces());
        }
        tree.full_context_menu = open.full_context;
        tree.page_context = kind == MenuKind::Page;
        tree.page_navigation_safe = open.page_navigation_tab.is_some_and(|tab| {
            self.tabs.active() == Some(tab)
                && self.multi_page.presented_tab(Some(tab)) == Some(tab)
                && self.multi_page.split_for_tab(tab).is_none()
        });
        tree.page_can_go_back = self.navigation.nav().can_go_back;
        tree.page_can_go_forward = self.navigation.nav().can_go_forward;
        open.tree = Some(tree);
        MenuUpdate {
            changes,
            published: Some(id),
            ..MenuUpdate::default()
        }
    }

    /// Retires a matching request before native close or browser callbacks can reenter.
    #[must_use]
    pub fn dismiss_menu(&mut self, id: NonZeroU32) -> MenuUpdate {
        let closed = self.menu().filter(|open| open.request.id == id).map(|_| id);
        if closed.is_some() {
            self.menus.open = None;
        }
        MenuUpdate {
            closed,
            ..MenuUpdate::default()
        }
    }
}

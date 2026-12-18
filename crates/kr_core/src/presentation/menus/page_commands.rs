//! The six potential shortcut cells at the top of a page context menu.

use crate::model::{
    menu::{IconRole, MenuIcon, MenuItem, MenuItemType, MenuTree},
    navigation::NavCommand,
    ui_text::{menu::MenuText, navigation::NavigationText},
};

/// A page command label, reused from the navigation or menu catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMenuLabel {
    Navigation(NavigationText),
    Menu(MenuText),
}

impl PageMenuLabel {
    /// Message identifier for render-time resolution.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Navigation(label) => label.fluent_id(),
            Self::Menu(label) => label.fluent_id(),
        }
    }
}

/// A toolbar cell with an optional host command or a safe built-in navigation fallback.
#[derive(Clone, Copy, Debug)]
pub struct PageMenuCell<'a> {
    pub icon: MenuIcon,
    pub label: PageMenuLabel,
    pub host_item: Option<&'a MenuItem>,
    pub navigation: Option<NavCommand>,
    pub default_shortcut: &'static str,
    pub enabled: bool,
}

/// The browser's page cells in Back, Forward, Reload, Cut, Copy, Paste order.
pub type PageMenuCells<'a> = [Option<PageMenuCell<'a>>; 6];

fn page_cell(
    role: &'static str,
    mirror: bool,
    label: PageMenuLabel,
    navigation: Option<NavCommand>,
    default_shortcut: &'static str,
) -> PageMenuCell<'static> {
    PageMenuCell {
        icon: MenuIcon {
            role: IconRole(role),
            mirror,
        },
        label,
        host_item: None,
        navigation,
        default_shortcut,
        enabled: false,
    }
}

/// Match only visible root commands by their original browser command IDs.
#[must_use]
pub fn page_menu_commands(tree: &MenuTree) -> PageMenuCells<'_> {
    use PageMenuLabel::{Menu, Navigation};
    let mut result = [None; 6];
    let Some(root) = tree.menus.first().filter(|_| tree.page_context) else {
        return result;
    };
    let commands = [
        (
            33000,
            page_cell(
                "back",
                true,
                Navigation(NavigationText::Back),
                Some(NavCommand::Back),
                "Alt+Left",
            ),
        ),
        (
            33001,
            page_cell(
                "forward",
                true,
                Navigation(NavigationText::Forward),
                Some(NavCommand::Forward),
                "Alt+Right",
            ),
        ),
        (
            33002,
            page_cell(
                "reload",
                false,
                Menu(MenuText::MenuRefresh),
                Some(NavCommand::Reload),
                "Ctrl+R",
            ),
        ),
        (
            36000,
            page_cell("cut", false, Menu(MenuText::MenuCut), None, "Ctrl+X"),
        ),
        (
            36001,
            page_cell("copy", false, Menu(MenuText::MenuCopy), None, "Ctrl+C"),
        ),
        (
            36003,
            page_cell(
                "clipboard_paste",
                false,
                Menu(MenuText::MenuPaste),
                None,
                "Ctrl+V",
            ),
        ),
    ];
    for ((source_id, mut cell), slot) in commands.into_iter().zip(&mut result) {
        let found = root.iter().find(|item| {
            item.is_visible()
                && item.kind == MenuItemType::Command
                && item
                    .metadata
                    .as_ref()
                    .is_some_and(|meta| meta.source_command_id == source_id)
        });
        if let Some(item) = found
            .filter(|_| cell.navigation != Some(NavCommand::Reload) || tree.page_navigation_safe)
        {
            cell.host_item = Some(item);
            cell.enabled = item.enabled;
        } else if tree.page_navigation_safe
            && let Some(navigation) = cell.navigation
        {
            cell.enabled = match navigation {
                NavCommand::Back => tree.page_can_go_back,
                NavCommand::Forward => tree.page_can_go_forward,
                NavCommand::Reload | NavCommand::Stop | NavCommand::Home => true,
            };
        } else {
            continue;
        }
        *slot = Some(cell);
    }
    result
}

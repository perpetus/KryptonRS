//! Rows of the New Tab button's container picker.

use crate::{
    model::{
        containers::ContainerCatalog,
        menu::{IconRole, MenuIcon, MenuItem, MenuItemType, MenuTree},
    },
    state::containers::container_glyph,
};

// Containers count up from 0, so the other rows count down from -1.
const NO_CONTAINER: i32 = -1;
const ADD: i32 = -2;
const MANAGE: i32 = -3;

/// Localized labels of the rows that aren't containers.
#[derive(Clone, Debug, Default)]
pub struct ContainerMenuLabels {
    pub new_tab: String,
    pub add: String,
    pub manage: String,
}

/// What a row built by [`container_menu`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerMenuAction<'a> {
    /// Opens a tab in this container, or in none when it's empty.
    Open(&'a str),
    Add,
    Manage,
}

/// Lists `catalog` in its order, between a tab without a container and the
/// commands that change the list. Returns `None` when containers are off.
#[must_use]
pub fn container_menu(catalog: &ContainerCatalog, labels: ContainerMenuLabels) -> Option<MenuTree> {
    if !catalog.available {
        return None;
    }
    let mut rows = vec![command(NO_CONTAINER, labels.new_tab, "add"), separator()];
    rows.extend(
        (0..)
            .zip(&catalog.entries)
            .map(|(command_id, entry)| MenuItem {
                command_id,
                label: entry.name.clone(),
                glyph: container_glyph(entry.icon).to_owned(),
                glyph_color: Some(entry.color),
                enabled: true,
                ..MenuItem::default()
            }),
    );
    if !catalog.entries.is_empty() {
        rows.push(separator());
    }
    rows.push(command(ADD, labels.add, "add"));
    rows.push(command(MANAGE, labels.manage, "settings"));
    Some(MenuTree {
        menus: vec![rows],
        ..MenuTree::default()
    })
}

/// Resolves a row built by [`container_menu`].
#[must_use]
pub fn container_menu_action(
    catalog: &ContainerCatalog,
    command_id: i32,
) -> Option<ContainerMenuAction<'_>> {
    Some(match command_id {
        NO_CONTAINER => ContainerMenuAction::Open(""),
        ADD => ContainerMenuAction::Add,
        MANAGE => ContainerMenuAction::Manage,
        _ => {
            let index = usize::try_from(command_id).ok()?;
            ContainerMenuAction::Open(&catalog.entries.get(index)?.id)
        }
    })
}

fn command(command_id: i32, label: String, icon: &'static str) -> MenuItem {
    MenuItem {
        command_id,
        label,
        enabled: true,
        role_icon: Some(MenuIcon {
            role: IconRole(icon),
            mirror: false,
        }),
        ..MenuItem::default()
    }
}

fn separator() -> MenuItem {
    MenuItem {
        kind: MenuItemType::Separator,
        ..MenuItem::default()
    }
}

//! Rows of the New Tab button's container picker.

use crate::{
    model::{
        containers::ContainerCatalog,
        menu::{MenuItem, MenuTree},
    },
    state::containers::container_glyph,
};

/// Lists `catalog` in its order. `label` names the row for a container name.
/// Returns `None` when there is nothing to pick.
#[must_use]
pub fn container_menu(
    catalog: &ContainerCatalog,
    label: impl Fn(&str) -> String,
) -> Option<MenuTree> {
    if !catalog.available || catalog.entries.is_empty() {
        return None;
    }
    let rows = (0..)
        .zip(&catalog.entries)
        .map(|(command_id, entry)| MenuItem {
            command_id,
            label: label(&entry.name),
            glyph: container_glyph(entry.icon).to_owned(),
            glyph_color: Some(entry.color),
            enabled: true,
            ..MenuItem::default()
        })
        .collect();
    Some(MenuTree {
        menus: vec![rows],
        ..MenuTree::default()
    })
}

/// The container a row built by [`container_menu`] opens.
#[must_use]
pub fn container_menu_choice(catalog: &ContainerCatalog, command_id: i32) -> Option<&str> {
    let index = usize::try_from(command_id).ok()?;
    catalog.entries.get(index).map(|entry| entry.id.as_str())
}

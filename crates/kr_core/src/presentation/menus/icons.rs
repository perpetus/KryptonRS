//! Semantic icon roles for host menu commands and compatibility glyphs.

use crate::model::{
    menu::{IconRole, MenuIcon, MenuItemType, MenuKind, MenuTree},
    space::Space,
    ui_text::folders::FoldersText,
};
use crate::presentation::menus::folder_menu::FolderMenuLabel;

#[path = "icon_tables.rs"]
mod tables;

#[derive(Clone, Copy)]
struct HostIcon {
    kind: MenuKind,
    command: i32,
    icon: MenuIcon,
    element: &'static str,
}

const fn icon(role: &'static str, mirror: bool) -> MenuIcon {
    MenuIcon {
        role: IconRole(role),
        mirror,
    }
}

const fn host_icon(
    kind: MenuKind,
    command: i32,
    role: &'static str,
    mirror: bool,
    element: &'static str,
) -> HostIcon {
    HostIcon {
        kind,
        command,
        icon: icon(role, mirror),
        element,
    }
}

/// Match only single-character host compatibility glyphs. Arbitrary menu art
/// and Unicode workspace symbols keep their original content.
#[must_use]
pub fn host_menu_glyph_role(glyph: &str) -> Option<MenuIcon> {
    let mut chars = glyph.chars();
    let glyph = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let index = tables::GLYPH_ROLES
        .binary_search_by_key(&glyph, |(glyph, _)| *glyph)
        .ok()?;
    tables::GLYPH_ROLES.get(index).map(|entry| entry.1)
}

/// Keep original command metadata ahead of explicit glyph fallback.
pub fn resolve_menu_icons(tree: &mut MenuTree, kind: MenuKind, target: u64) {
    // Other action menus use request-local command IDs that can overlap translation.
    const TRANSLATE_ACTION: u64 = 7 << 56;
    let match_metadata = kind != MenuKind::Action || target == TRANSLATE_ACTION;
    for item in tree.menus.iter_mut().flatten() {
        if item.kind == MenuItemType::Separator {
            continue;
        }
        if let Some(source) = item.metadata.as_ref().filter(|_| match_metadata) {
            let index = tables::HOST_ICONS
                .binary_search_by_key(&(kind as u32, source.source_command_id), |entry| {
                    (entry.kind as u32, entry.command)
                });
            if let Some(entry) = index.ok().and_then(|index| tables::HOST_ICONS.get(index)) {
                item.role_icon = Some(entry.icon);
            } else if !source.element_identifier.is_empty()
                && let Some(entry) = tables::HOST_ICONS
                    .iter()
                    .find(|entry| entry.kind == kind && entry.element == source.element_identifier)
            {
                item.role_icon = Some(entry.icon);
            }
        }
        if item.role_icon.is_none() {
            item.role_icon = host_menu_glyph_role(&item.glyph);
        }
    }
}

/// Workspace switcher radio rows match both the catalog position and decoded name.
pub fn resolve_space_menu_icons(tree: &mut MenuTree, spaces: &[Space]) {
    const FIRST_WORKSPACE_COMMAND: i64 = 100;
    let Some(root) = tree.menus.first_mut() else {
        return;
    };
    for item in root
        .iter_mut()
        .filter(|item| item.kind == MenuItemType::Radio)
    {
        let Some(source) = &item.metadata else {
            continue;
        };
        let offset = i64::from(source.source_command_id) - FIRST_WORKSPACE_COMMAND;
        let Some(space) = usize::try_from(offset)
            .ok()
            .and_then(|index| spaces.get(index))
        else {
            continue;
        };
        if !same_space_name(&item.label, &space.name) {
            continue;
        }
        item.glyph.clone_from(&space.glyph);
        item.role_icon = space.glyph.is_empty().then_some(icon("home", false));
    }
}

fn same_space_name(label: &str, name: &str) -> bool {
    let mut label = label.bytes().peekable();
    let mut name = name.bytes();
    while let Some(byte) = label.next() {
        if byte == b'&' && label.peek() == Some(&b'&') {
            label.next();
        }
        if name.next() != Some(byte) {
            return false;
        }
    }
    name.next().is_none()
}

/// Semantic roles for the native folder menu's locally built rows.
#[must_use]
pub const fn folder_menu_icon(label: FolderMenuLabel) -> Option<MenuIcon> {
    use FoldersText as Text;
    let role = match label {
        FolderMenuLabel::NewTab => "tab",
        FolderMenuLabel::Folder(
            Text::NewSubfolder
            | Text::RenameFolder
            | Text::LiveFolderSettings
            | Text::MoveFolderToRoot
            | Text::UnpackFolder
            | Text::LiveFolderMenu
            | Text::MoveFolderMenu,
        ) => "folder",
        FolderMenuLabel::Folder(Text::ChangeIcon) => "image",
        FolderMenuLabel::Folder(Text::RefreshLiveFolder) => "reload",
        FolderMenuLabel::Folder(Text::RestoreLiveItems) => "close",
        FolderMenuLabel::Folder(Text::MoveFolderWorkspace) => "apps",
        FolderMenuLabel::Folder(Text::DeleteFolder) => "delete",
        FolderMenuLabel::Folder(Text::LiveFolderSignIn) => "person",
        FolderMenuLabel::Folder(_) => return None,
    };
    Some(icon(role, false))
}

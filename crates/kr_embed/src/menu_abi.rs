//! Browser menu requests and snapshots.

#![expect(
    unsafe_code,
    reason = "reads borrowed C menu arrays with independent row sizes"
)]

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
    num::NonZeroU32,
};

use kr_abi_types::{KrMenu, KrMenuItem, KrRect, KrShellUI, KrStr};
use kr_core::{
    core::{
        color::Color,
        ids::{ActionId, ImageId},
    },
    model::{
        menu::{MenuItem, MenuItemType, MenuKind, MenuTree},
        menu_metadata::MenuMetadataFlag,
        mnemonic::parse_mnemonic,
    },
};

use crate::platform;

use crate::reentrancy;
use crate::{
    abi_input::{Record, field, records, rect, text},
    menu_metadata_abi,
    shell::with_shell,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.request_context_menu = Some(request_context_menu);
    table.show_menu = Some(show_menu);
    table.show_menu_with_glyphs = Some(show_menu);
    table.show_menu_panel = Some(show_panel);
    table.show_menu_panel_with_tiles = Some(show_panel);
    table.dismiss_menu = Some(dismiss_menu);
}

extern "C" fn request_context_menu(handle: *mut c_void, kind: u32, target: u64, anchor: KrRect) {
    with_shell(handle, (), |shell| {
        let (Some(kind), Some(anchor)) = (menu_kind(kind), rect(anchor)) else {
            return;
        };
        {
            // `WinUIShellView::FullContextMenuRequested` (`shell_view.cpp:1476-1478`).

            let full_context = platform::shift_pressed();
            let id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
                crate::shell::with_live(id, |live| {
                    live.update_session_direct(cx, |s, cx, snap| {
                        let _update = s.request_menu(kind, target, anchor, full_context, cx);
                        snap.menu_id = s.menu().map(|open| open.request.id);
                        snap.menu_kind = s.menu().map(|open| open.request.kind);
                    });
                });
            });
        }
    });
}

unsafe extern "C" fn show_menu(
    handle: *mut c_void,
    id: u32,
    data: *const KrMenu,
    count: usize,
    stride: usize,
) {
    // SAFETY: The ABI provides the menu arrays and nested data until return.
    unsafe { show(handle, id, data, count, stride, false) };
}

unsafe extern "C" fn show_panel(
    handle: *mut c_void,
    id: u32,
    data: *const KrMenu,
    count: usize,
    stride: usize,
) {
    // SAFETY: The ABI provides the menu arrays and nested data until return.
    unsafe { show(handle, id, data, count, stride, true) };
}

unsafe fn show(
    handle: *mut c_void,
    id: u32,
    data: *const KrMenu,
    count: usize,
    stride: usize,
    panel: bool,
) {
    with_shell(handle, (), |shell| {
        let Some(id) = NonZeroU32::new(id) else {
            return;
        };
        // SAFETY: The callback receives the menu arrays and nested data for this call.
        let Some(tree) = (unsafe { read_tree(data, count, stride, panel) }) else {
            log::warn!("embed: invalid browser menu snapshot");
            return;
        };
        {
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                crate::shell::with_live(shell_id, |live| {
                    live.update_session_direct(cx, |s, cx, snap| {
                        let _update = s.show_menu(id, tree, cx);
                        snap.menu_id = s.menu().map(|open| open.request.id);
                        snap.menu_kind = s.menu().map(|open| open.request.kind);
                    });
                });
            });
        }
    });
}

extern "C" fn dismiss_menu(handle: *mut c_void, id: u32) {
    with_shell(handle, (), |shell| {
        if let Some(id) = NonZeroU32::new(id) {
            {
                let shell_id = shell.id;
                reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                    crate::shell::with_live(shell_id, |live| {
                        live.update_session_direct(cx, |s, cx, snap| {
                            let _update = s.menu_unavailable(id, cx);
                            snap.menu_id = s.menu().map(|open| open.request.id);
                            snap.menu_kind = s.menu().map(|open| open.request.kind);
                        });
                    });
                });
            }
        }
    });
}

unsafe fn read_tree(
    data: *const KrMenu,
    count: usize,
    stride: usize,
    panel: bool,
) -> Option<MenuTree> {
    let minimum = offset_of!(KrMenu, item_size) + size_of::<usize>();
    // SAFETY: The host owns this array and the supplied row extent.
    let menus = unsafe { records(data, count, stride, minimum) }?;
    let menus = menus
        .map(|menu| {
            let menu = menu?;
            let minimum_item = offset_of!(KrMenuItem, glyph) + size_of::<KrStr>();
            // SAFETY: The host supplies each nested array for the same call.
            let items = unsafe {
                records(
                    field!(menu, KrMenu, items)?,
                    field!(menu, KrMenu, count)?,
                    field!(menu, KrMenu, item_size)?,
                    minimum_item,
                )
            }?;
            items
                .map(|row| {
                    // SAFETY: All row attachments are owned by the host during conversion.
                    unsafe { read_item(&row?, count) }
                })
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;
    valid_graph(&menus).then_some(MenuTree {
        menus,
        panel,
        ..MenuTree::default()
    })
}

unsafe fn read_item(record: &Record<'_, KrMenuItem>, menu_count: usize) -> Option<MenuItem> {
    let kind = item_type(field!(record, KrMenuItem, type_)?)?;
    let submenu = match field!(record, KrMenuItem, submenu)? {
        -1 if !matches!(
            kind,
            MenuItemType::Submenu
                | MenuItemType::Header
                | MenuItemType::Controls
                | MenuItemType::Grid
                | MenuItemType::Section
                | MenuItemType::Footer
        ) =>
        {
            None
        }
        index => Some(
            usize::try_from(index)
                .ok()
                .filter(|&index| index < menu_count)?,
        ),
    };
    let metadata =
        if let Some(data) = field!(record, KrMenuItem, metadata).filter(|data| !data.is_null()) {
            // SAFETY: The host supplies metadata, if present, for the duration of the menu call.
            Some(unsafe { menu_metadata_abi::read(data) }?)
        } else {
            None
        };
    // SAFETY: The host owns the label buffer until return.
    let label = unsafe { text(field!(record, KrMenuItem, label)?) }?;
    let (label, access_key) = if metadata
        .as_ref()
        .is_some_and(|metadata| metadata.flags.has(MenuMetadataFlag::MayHaveMnemonics))
    {
        let parsed = parse_mnemonic(label);
        (parsed.text.into_owned(), parsed.access_key)
    } else {
        (label.to_owned(), None)
    };
    // SAFETY: The host owns the accelerator buffer until return.
    let accelerator = unsafe { text(field!(record, KrMenuItem, accelerator)?) }?.to_owned();
    // SAFETY: The host owns the glyph buffer until return.
    let glyph = unsafe { text(field!(record, KrMenuItem, glyph)?) }?.to_owned();
    let badge = if let Some(value) = field!(record, KrMenuItem, badge) {
        // SAFETY: The host owns the optional badge buffer until return.
        unsafe { text(value) }?.to_owned()
    } else {
        String::new()
    };
    let flags = field!(record, KrMenuItem, flags)?;
    Some(MenuItem {
        command_id: field!(record, KrMenuItem, command_id)?,
        kind,
        enabled: flags & kr_abi_types::KrMenuItemFlags_KR_MENU_ITEM_ENABLED.cast_unsigned() != 0,
        checked: flags & kr_abi_types::KrMenuItemFlags_KR_MENU_ITEM_CHECKED.cast_unsigned() != 0,
        keep_open: flags & kr_abi_types::KrMenuItemFlags_KR_MENU_ITEM_KEEP_OPEN.cast_unsigned()
            != 0,
        more: flags & kr_abi_types::KrMenuItemFlags_KR_MENU_ITEM_MORE.cast_unsigned() != 0,
        label,
        accelerator,
        access_key,
        icon: ImageId::from_raw(field!(record, KrMenuItem, icon)?),
        submenu,
        glyph,
        metadata,
        badge,
        badge_color: Color(field!(record, KrMenuItem, badge_color).unwrap_or_default()),
        reorderable_extension: field!(record, KrMenuItem, reorderable_extension)
            .and_then(ActionId::from_raw),
        ..MenuItem::default()
    })
}

fn valid_graph(menus: &[Vec<MenuItem>]) -> bool {
    let mut incoming = vec![0_usize; menus.len()];
    for submenu in menus.iter().flatten().filter_map(|item| item.submenu) {
        let Some(count) = incoming.get_mut(submenu) else {
            return false;
        };
        *count += 1;
    }
    let mut ready = incoming
        .iter()
        .enumerate()
        .filter_map(|(index, &count)| (count == 0).then_some(index))
        .collect::<Vec<_>>();
    let mut visited = 0;
    while let Some(index) = ready.pop() {
        let Some(items) = menus.get(index) else {
            return false;
        };
        visited += 1;
        for submenu in items.iter().filter_map(|item| item.submenu) {
            let Some(count) = incoming.get_mut(submenu) else {
                return false;
            };
            *count -= 1;
            if *count == 0 {
                ready.push(submenu);
            }
        }
    }
    visited == menus.len()
}

fn item_type(value: u32) -> Option<MenuItemType> {
    match value {
        0 => Some(MenuItemType::Command),
        1 => Some(MenuItemType::Check),
        2 => Some(MenuItemType::Radio),
        3 => Some(MenuItemType::Separator),
        4 => Some(MenuItemType::Submenu),
        5 => Some(MenuItemType::Title),
        6 => Some(MenuItemType::Header),
        7 => Some(MenuItemType::Controls),
        8 => Some(MenuItemType::Grid),
        9 => Some(MenuItemType::Section),
        10 => Some(MenuItemType::Footer),
        _ => None,
    }
}

fn menu_kind(value: u32) -> Option<MenuKind> {
    match value {
        0 => Some(MenuKind::App),
        1 => Some(MenuKind::Tab),
        2 => Some(MenuKind::BackHistory),
        3 => Some(MenuKind::ForwardHistory),
        4 => Some(MenuKind::Reload),
        5 => Some(MenuKind::Action),
        6 => Some(MenuKind::Sidebar),
        7 => Some(MenuKind::Space),
        8 => Some(MenuKind::Settings),
        9 => Some(MenuKind::Theme),
        10 => Some(MenuKind::Create),
        11 => Some(MenuKind::Page),
        12 => Some(MenuKind::Workspaces),
        13 => Some(MenuKind::Library),
        14 => Some(MenuKind::SiteData),
        15 => Some(MenuKind::SidebarLayout),
        16 => Some(MenuKind::Security),
        _ => None,
    }
}

//! Incremental tab publication from the host tab strip.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed tab payloads at the C boundary"
)]

use std::{
    collections::HashSet,
    ffi::c_void,
    fmt::Display,
    mem::{offset_of, size_of},
    sync::Arc,
};

use gpui::App;
use kr_abi_types::{
    KrImageId, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrTab,
    KrTabId, KrTabPreview,
};
use kr_core::state::store::Changes;
use kr_core::{
    TabId,
    core::{
        color::Color,
        flags::Flags,
        ids::{FolderId, ImageId, SpaceId},
    },
    model::tabs::{Tab, TabPreviewData, TabPreviewFlag},
};

use crate::address_abi::schedule_effects;
use crate::{
    abi_input::{Record, field, records, text},
    address_abi::snapshot_address_state,
    shell::{Shell, with_live, with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.tab_inserted = Some(insert);
    table.tab_updated = Some(update);
    table.tab_moved = Some(move_tab);
    table.tab_removed = Some(remove);
    table.set_active_tab = Some(set_active);
    table.set_tab_page_color = Some(set_page_color);
    table.set_tab_preview = Some(set_preview);
    table.set_tabs = Some(set_tabs);
}

/// Asks the browser for its whole list when one change did not fit this one.
///
/// Without it, every later change would build on a list that differs.
fn refused(shell: &Shell, entry: &str, error: &dyn Display, cx: &mut App) {
    log::warn!("embed: {entry}: {error}");
    let id = shell.id;
    cx.defer(move |cx| with_live(id, |live| live.host.request_tabs(cx)));
}

/// The record and its strings are valid until the host call returns.
unsafe fn read_tab(data: *const KrTab) -> Option<Tab> {
    // SAFETY: The callback receives the size prefix of the browser's tab.
    let record = unsafe { Record::new(data) }?;
    // SAFETY: The browser keeps the record's strings readable for the call.
    unsafe { read_record(&record) }
}

/// The record's strings are valid until the host call returns.
unsafe fn read_record(record: &Record<'_, KrTab>) -> Option<Tab> {
    let favicon = field!(record, KrTab, favicon)?;
    let title = field!(record, KrTab, title)?;
    let url = field!(record, KrTab, url)?;
    // SAFETY: The browser keeps both string buffers alive until return.
    let title: Arc<str> = unsafe { text(title) }?.into();
    // SAFETY: The browser keeps both string buffers alive until return.
    let url = unsafe { text(url) }?.to_owned();
    Some(Tab {
        id: TabId::from_raw(field!(record, KrTab, id)?)?,
        space: SpaceId::from_raw(field!(record, KrTab, space)?),
        flags: Flags::from_bits(field!(record, KrTab, flags)?),
        title,
        url,
        favicon: ImageId::from_raw(favicon),
        folder: field!(record, KrTab, folder).and_then(FolderId::from_raw),
        page_color: Color::default(),
    })
}

unsafe extern "C" fn insert(handle: *mut c_void, index: usize, data: *const KrTab) {
    with_shell(handle, (), |shell| {
        // SAFETY: The ABI guarantees a call-scoped tab payload and string buffers.
        let Some(tab) = (unsafe { read_tab(data) }) else {
            log::warn!("embed: tab_inserted: unreadable tab");
            return;
        };
        {
            shell.snapshot_mut().record_tab_insert(tab.id, tab.space);
            shell.mutate_session(
                move |store, snap| {
                    let id = tab.id;
                    let space = tab.space;
                    match store.insert_tab(index, tab) {
                        Ok(changes) => {
                            snap.record_tab_insert(id, space);
                            (changes, Ok(()))
                        }
                        Err(error) => {
                            snap.sync_tabs_from_store(store);
                            (Changes::EMPTY, Err(error))
                        }
                    }
                },
                |shell, result, cx| {
                    if let Err(error) = result {
                        refused(shell, "tab_inserted", &error, cx);
                    }
                },
            );
        }
    });
}

unsafe extern "C" fn update(handle: *mut c_void, data: *const KrTab) {
    with_shell(handle, (), |shell| {
        // SAFETY: The ABI guarantees a call-scoped tab payload and string buffers.
        let Some(tab) = (unsafe { read_tab(data) }) else {
            log::warn!("embed: tab_updated: unreadable tab");
            return;
        };
        {
            shell.snapshot_mut().record_tab_update(tab.id, tab.space);
            shell.mutate_session(
                move |store, snap| {
                    let id = tab.id;
                    let space = tab.space;
                    match store.update_tab(tab) {
                        Ok(changes) => {
                            snap.record_tab_update(id, space);
                            (changes, Ok(()))
                        }
                        Err(error) => {
                            snap.sync_tabs_from_store(store);
                            (Changes::EMPTY, Err(error))
                        }
                    }
                },
                |shell, result, cx| {
                    if let Err(error) = result {
                        refused(shell, "tab_updated", &error, cx);
                    }
                },
            );
        }
    });
}

extern "C" fn move_tab(handle: *mut c_void, id: u64, index: usize) {
    with_shell(handle, (), |shell| {
        if let Some(id) = TabId::from_raw(id) {
            shell.mutate_session(
                move |store, _| match store.move_tab(id, index) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                },
                |shell, result, cx| {
                    if let Err(error) = result {
                        refused(shell, "tab_moved", &error, cx);
                    }
                },
            );
        }
    });
}

extern "C" fn remove(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        if let Some(id) = TabId::from_raw(id) {
            {
                shell.snapshot_mut().record_tab_remove(id);
                shell.mutate_session(
                    move |store, snap| match store.remove_tab(id) {
                        Ok(changes) => {
                            snap.record_tab_remove(id);
                            (changes, Ok(()))
                        }
                        Err(error) => {
                            snap.sync_tabs_from_store(store);
                            (Changes::EMPTY, Err(error))
                        }
                    },
                    |shell, result, cx| {
                        if let Err(error) = result {
                            refused(shell, "tab_removed", &error, cx);
                        }
                    },
                );
            }
        }
    });
}

extern "C" fn set_active(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        shell.snapshot_mut().record_command_bar_open(false);
        shell.mutate_session(
            move |store, _| match store.set_active_tab(TabId::from_raw(id)) {
                Ok(effects) => {
                    let state = snapshot_address_state(store, &effects);
                    (effects.changes, Ok((effects, state)))
                }
                Err(error) => (Changes::EMPTY, Err(error)),
            },
            |shell, result, cx| match result {
                Ok((effects, state)) => schedule_effects(shell, effects, state, cx),
                Err(error) => refused(shell, "set_active_tab", &error, cx),
            },
        );
    });
}

/// Replaces the whole list, which the browser sends after `request_tabs`.
unsafe extern "C" fn set_tabs(
    handle: *mut c_void,
    input: *const KrTab,
    count: usize,
    stride: usize,
    active: KrTabId,
) -> KrResult {
    with_result(handle, |shell| {
        let minimum = offset_of!(KrTab, favicon) + size_of::<KrImageId>();
        // SAFETY: The browser keeps the array readable for the call.
        let Some(rows) = (unsafe { records(input, count, stride, minimum) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let tabs = rows
            // SAFETY: The browser keeps every record's strings readable for the call.
            .map(|row| unsafe { read_record(&row?) })
            .collect::<Option<Vec<_>>>();
        let Some(tabs) = tabs else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let active = TabId::from_raw(active);
        let listed: HashSet<_> = tabs.iter().map(|tab| tab.id).collect();
        if listed.len() != tabs.len() || active.is_some_and(|id| !listed.contains(&id)) {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        shell.mutate_session(
            move |store, snap| {
                let result = store.replace_tabs(tabs, active);
                snap.sync_tabs_from_store(store);
                match result {
                    Ok(effects) => {
                        let state = snapshot_address_state(store, &effects);
                        (effects.changes, Ok((effects, state)))
                    }
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            },
            |shell, result, cx| match result {
                Ok((effects, state)) => schedule_effects(shell, effects, state, cx),
                // Asking again would only repeat it.
                Err(error) => log::warn!("embed: set_tabs: {error}"),
            },
        );
        KrResult_KR_OK
    })
}

extern "C" fn set_page_color(handle: *mut c_void, id: u64, color: u32) -> KrResult {
    with_shell(handle, KrResult_KR_ERR_INVALID_ARGUMENT, |shell| {
        let Some(id) = TabId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        {
            if let Some(ok) = shell.try_mutate_session(move |store, _| {
                match store.set_tab_page_color(id, Color(color)) {
                    Ok(changes) => (changes, true),
                    Err(_) => (Changes::EMPTY, false),
                }
            }) {
                return if ok {
                    KrResult_KR_OK
                } else {
                    KrResult_KR_ERR_INVALID_ARGUMENT
                };
            }
            if !shell.snapshot().has_tab(id) {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_tab_page_color(id, Color(color))
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
    })
}

unsafe extern "C" fn set_preview(
    handle: *mut c_void,
    request: u32,
    data: *const KrTabPreview,
) -> KrResult {
    with_shell(handle, KrResult_KR_ERR_INVALID_ARGUMENT, |shell| {
        // SAFETY: The host supplies the prefix and any borrowed labels for the call.
        let Some((tab, data)) = (unsafe { read_preview(data) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.mutate_session_changes(move |store| store.set_tab_preview(request, tab, data));
        KrResult_KR_OK
    })
}

unsafe fn read_preview(data: *const KrTabPreview) -> Option<(TabId, TabPreviewData)> {
    // SAFETY: The caller supplies the size prefix of this payload.
    let record = unsafe { Record::new(data) }?;
    let flags = field!(record, KrTabPreview, flags)?;
    let mut preview = TabPreviewData {
        flags: Flags::from_bits(flags),
        memory_usage_bytes: field!(record, KrTabPreview, memory_usage_bytes)?,
        thumbnail: field!(record, KrTabPreview, thumbnail).and_then(ImageId::from_raw),
        ..TabPreviewData::default()
    };
    if preview.flags.has(TabPreviewFlag::LabelsProvided) {
        // SAFETY: The browser supplies the four label buffers until return.
        preview.title = unsafe { text(field!(record, KrTabPreview, title)?) }?.into();
        // SAFETY: The browser supplies the four label buffers until return.
        preview.domain = unsafe { text(field!(record, KrTabPreview, domain)?) }?.into();
        // SAFETY: The browser supplies the four label buffers until return.
        preview.memory_text = unsafe { text(field!(record, KrTabPreview, memory_text)?) }?.into();
        // SAFETY: The browser supplies the four label buffers until return.
        preview.status = unsafe { text(field!(record, KrTabPreview, status)?) }?.into();
    }
    Some((
        TabId::from_raw(field!(record, KrTabPreview, tab)?)?,
        preview,
    ))
}

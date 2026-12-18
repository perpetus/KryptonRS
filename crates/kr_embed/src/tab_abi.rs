//! Incremental tab publication from the host tab strip.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed tab payloads at the C boundary"
)]

use std::{ffi::c_void, sync::Arc};

use kr_abi_types::{
    KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrTab, KrTabPreview,
};
#[cfg(feature = "embed-shell")]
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

#[cfg(not(feature = "embed-shell"))]
use crate::address_abi::dispatch_effects;
#[cfg(feature = "embed-shell")]
use crate::address_abi::schedule_effects;
#[cfg(not(feature = "embed-shell"))]
use crate::reentrancy;
use crate::{
    abi_input::{Record, field, text},
    address_abi::snapshot_address_state,
    spike::with_shell,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.tab_inserted = Some(insert);
    table.tab_updated = Some(update);
    table.tab_moved = Some(move_tab);
    table.tab_removed = Some(remove);
    table.set_active_tab = Some(set_active);
    table.set_tab_page_color = Some(set_page_color);
    table.set_tab_preview = Some(set_preview);
}

/// The record and its strings are valid until the host call returns.
unsafe fn read_tab(data: *const KrTab) -> Option<Tab> {
    // SAFETY: The callback receives the size prefix of the browser's tab.
    let record = unsafe { Record::new(data) }?;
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
            return;
        };
        #[cfg(feature = "embed-shell")]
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
                |_, result, _| warn("tab_inserted", result),
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        warn(
            "tab_inserted",
            shell.store.borrow_mut().insert_tab(index, tab),
        );
    });
}

unsafe extern "C" fn update(handle: *mut c_void, data: *const KrTab) {
    with_shell(handle, (), |shell| {
        // SAFETY: The ABI guarantees a call-scoped tab payload and string buffers.
        let Some(tab) = (unsafe { read_tab(data) }) else {
            return;
        };
        #[cfg(feature = "embed-shell")]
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
                |_, result, _| warn("tab_updated", result),
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        warn("tab_updated", shell.store.borrow_mut().update_tab(tab));
    });
}

extern "C" fn move_tab(handle: *mut c_void, id: u64, index: usize) {
    with_shell(handle, (), |shell| {
        if let Some(id) = TabId::from_raw(id) {
            #[cfg(feature = "embed-shell")]
            shell.mutate_session(
                move |store, _| match store.move_tab(id, index) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                },
                |_, result, _| warn("tab_moved", result),
            );
            #[cfg(not(feature = "embed-shell"))]
            warn("tab_moved", shell.store.borrow_mut().move_tab(id, index));
        }
    });
}

extern "C" fn remove(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        if let Some(id) = TabId::from_raw(id) {
            #[cfg(feature = "embed-shell")]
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
                    |_, result, _| warn("tab_removed", result),
                );
            }
            #[cfg(not(feature = "embed-shell"))]
            warn("tab_removed", shell.store.borrow_mut().remove_tab(id));
        }
    });
}

extern "C" fn set_active(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        {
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
                    Err(error) => warn::<()>("set_active_tab", Err(error)),
                },
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let mut store = shell.store.borrow_mut();
            let result = store.set_active_tab(TabId::from_raw(id));
            match result {
                Ok(effects) => {
                    let state = snapshot_address_state(&store, &effects);
                    drop(store);
                    let shell_id = shell.id;
                    reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                        crate::spike::with_live(shell_id, |live| {
                            dispatch_effects(live, &effects, state.as_ref(), cx);
                        });
                    });
                }
                Err(error) => {
                    drop(store);
                    warn::<()>("set_active_tab", Err(error));
                }
            }
        }
    });
}

extern "C" fn set_page_color(handle: *mut c_void, id: u64, color: u32) -> KrResult {
    with_shell(handle, KrResult_KR_ERR_INVALID_ARGUMENT, |shell| {
        let Some(id) = TabId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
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
        #[cfg(not(feature = "embed-shell"))]
        {
            if shell
                .store
                .borrow_mut()
                .set_tab_page_color(id, Color(color))
                .is_ok()
            {
                KrResult_KR_OK
            } else {
                KrResult_KR_ERR_INVALID_ARGUMENT
            }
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
        #[cfg(feature = "embed-shell")]
        shell.mutate_session_changes(move |store| store.set_tab_preview(request, tab, data));
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell.store.borrow_mut().set_tab_preview(request, tab, data);
        }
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

fn warn<T>(entry: &str, result: kr_core::core::result::Result<T>) {
    if let Err(error) = result {
        log::warn!("embed: {entry}: {error}");
    }
}

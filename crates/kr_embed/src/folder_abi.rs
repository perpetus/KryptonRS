//! Folder publication and host requests to edit row titles.
#![expect(
    unsafe_code,
    reason = "validates size-prefixed folder and title payloads from the host"
)]

#[cfg(feature = "embed-shell")]
use crate::spike::{Shell, read_live};
use crate::{
    abi_input::{Record, field, owned, variant},
    spike::with_result,
};
use kr_abi_types::{
    KrFolder, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrStr,
};
use kr_core::{
    core::ids::{FolderId, SpaceId, TabId},
    model::folder::{Folder, LiveFolderProvider},
};
use std::ffi::c_void;

pub(super) fn install(table: &mut KrShellUI) {
    table.upsert_folder = Some(upsert);
    table.remove_folder = Some(remove);
    table.request_folder_rename = Some(request_folder_rename);
    table.request_feed_folder = Some(request_feed_folder);
    table.show_tab_rename_editor = Some(show_tab_rename);
}

unsafe fn read_folder(input: *const KrFolder) -> Option<Folder> {
    // SAFETY: The host supplies a readable size-prefixed record through the callback.
    let record = unsafe { Record::new(input) }?;
    let name = field!(record, KrFolder, name)?;
    let glyph = field!(record, KrFolder, glyph)?;
    // SAFETY: Borrowed strings are valid through the call.
    let name = unsafe { owned(name) }?;
    // SAFETY: As above.
    let glyph = unsafe { owned(glyph) }?;
    let mut folder = Folder {
        id: FolderId::from_raw(field!(record, KrFolder, id)?)?,
        space: SpaceId::from_raw(field!(record, KrFolder, space)?),
        parent: FolderId::from_raw(field!(record, KrFolder, parent)?),
        name,
        glyph,
        order: field!(record, KrFolder, order)?,
        tab_slot: 0,
        collapsed: field!(record, KrFolder, collapsed)?,
        live_kind: LiveFolderProvider::Off,
        live_source: String::new(),
        live_interval_minutes: 0,
        live_max_items: 0,
        live_status: String::new(),
        live_supported: false,
    };
    if let Some(live_status) = field!(record, KrFolder, live_status) {
        let source = field!(record, KrFolder, live_source)?;
        if source.size > 2048 || live_status.size > 512 {
            return None;
        }
        folder.live_kind = variant(
            field!(record, KrFolder, live_kind)?,
            &[
                LiveFolderProvider::Off,
                LiveFolderProvider::Rss,
                LiveFolderProvider::PullRequests,
                LiveFolderProvider::Issues,
            ],
        )?;
        // SAFETY: The host keeps both sized strings live for the call.
        let source = unsafe { owned(source) }?;
        // SAFETY: As above.
        let live_status = unsafe { owned(live_status) }?;
        folder.live_source = source;
        folder.live_status = live_status;
        folder.live_interval_minutes = field!(record, KrFolder, live_interval_minutes)?;
        folder.live_max_items = field!(record, KrFolder, live_max_items)?;
        folder.live_supported = true;
    }
    Some(folder)
}

unsafe extern "C" fn upsert(handle: *mut c_void, data: *const KrFolder) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the record and string storage during this call.
        let Some(folder) = (unsafe { read_folder(data) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            shell.mutate_session(
                move |store, _| match store.upsert_folder(folder) {
                    Ok(changes) => (changes, true),
                    Err(_) => (kr_core::state::store::Changes::EMPTY, false),
                },
                |_, accepted, _| {
                    if !accepted {
                        log::warn!("embed: rejected folder upsert");
                    }
                },
            );
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        crate::abi_input::status(shell.store.borrow_mut().upsert_folder(folder))
    })
}

unsafe extern "C" fn remove(handle: *mut c_void, id: u64) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = FolderId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            shell.mutate_session(
                move |store, _| match store.remove_folder(id) {
                    Ok(changes) => (changes, true),
                    Err(_) => (kr_core::state::store::Changes::EMPTY, false),
                },
                |_, accepted, _| {
                    if !accepted {
                        log::warn!("embed: rejected folder removal");
                    }
                },
            );
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        crate::abi_input::status(shell.store.borrow_mut().remove_folder(id))
    })
}

#[cfg(feature = "embed-shell")]
fn interaction_guard(shell: &Shell) -> impl Fn() -> bool + 'static + use<> {
    let id = shell.id;
    let generation = shell.address_focus_generation(false);
    move || {
        generation.is_some_and(|generation| {
            read_live(id, |live| live.address_focus_generation(false)) == Some(Some(generation))
        })
    }
}

unsafe extern "C" fn request_folder_rename(
    handle: *mut c_void,
    space: u64,
    folder: u64,
) -> KrResult {
    with_result(handle, |shell| {
        let (Some(space), Some(folder)) = (SpaceId::from_raw(space), FolderId::from_raw(folder))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let eligible = interaction_guard(shell);
            shell.defer_session(move |session, cx| {
                session.request_folder_rename(space, folder, eligible, cx);
            });
        }
        #[cfg(not(feature = "embed-shell"))]
        let _ = (shell, space, folder);
        KrResult_KR_OK
    })
}

unsafe extern "C" fn request_feed_folder(handle: *mut c_void, space: u64) -> KrResult {
    with_result(handle, |shell| {
        let Some(space) = SpaceId::from_raw(space) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let eligible = interaction_guard(shell);
            shell.defer_session(move |session, cx| {
                session.request_feed_folder(space, eligible, cx);
            });
        }
        #[cfg(not(feature = "embed-shell"))]
        let _ = (shell, space);
        KrResult_KR_OK
    })
}

unsafe extern "C" fn show_tab_rename(handle: *mut c_void, tab: u64, title: KrStr) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the length-delimited title live for the call.
        let (Some(tab), Some(title)) = (TabId::from_raw(tab), unsafe { owned(title) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let eligible = interaction_guard(shell);
            shell.defer_session(move |session, cx| {
                session.show_tab_rename_editor(tab, title, eligible, cx);
            });
        }
        #[cfg(not(feature = "embed-shell"))]
        let _ = (shell, tab, title);
        KrResult_KR_OK
    })
}

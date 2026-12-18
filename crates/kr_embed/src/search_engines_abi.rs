//! Search engine catalog and default-browser state ABI slots.

#![expect(
    unsafe_code,
    reason = "reads size-checked search engine and default-browser ABI descriptors"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrDefaultBrowserState, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK,
    KrSearchEngine, KrSearchEngineId, KrShellUI,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImageId, SearchEngineId},
    },
    model::browser_services::{DefaultBrowserFlag, SearchEngine, SearchEngineFlag},
    state::store::Changes,
};

use crate::{
    abi_input::{Record, field, owned, status},
    spike::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_default_browser_state = Some(set_default_browser_state);
    table.upsert_search_engine = Some(upsert_search_engine);
    table.remove_search_engine = Some(remove_search_engine);
}

unsafe extern "C" fn set_default_browser_state(
    handle: *mut c_void,
    input: *const KrDefaultBrowserState,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies at least the size prefix for the duration of the call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(raw_flags) = field!(record, KrDefaultBrowserState, flags) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        const KNOWN_FLAGS: u32 = (1 << 4) - 1;
        let flags: Flags<DefaultBrowserFlag> = Flags::from_bits(raw_flags & KNOWN_FLAGS);
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.set_default_browser(flags) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.set_default_browser(flags).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().set_default_browser(flags))
    })
}

unsafe extern "C" fn upsert_search_engine(
    handle: *mut c_void,
    input: *const KrSearchEngine,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies at least the size prefix for the duration of the call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(raw_id), Some(raw_flags), Some(order), Some(name), Some(keyword), Some(icon)) = (
            field!(record, KrSearchEngine, id),
            field!(record, KrSearchEngine, flags),
            field!(record, KrSearchEngine, order),
            field!(record, KrSearchEngine, name),
            field!(record, KrSearchEngine, keyword),
            field!(record, KrSearchEngine, icon),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(id) = SearchEngineId::from_raw(raw_id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: Both KrStr descriptors refer to live host memory for this call.
        let (Some(name), Some(keyword)) = (unsafe { owned(name) }, unsafe { owned(keyword) })
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        const KNOWN_FLAGS: u32 = (1 << 2) - 1;
        let engine = SearchEngine {
            id,
            flags: Flags::from_bits(raw_flags & KNOWN_FLAGS),
            order,
            name,
            keyword,
            icon: ImageId::from_raw(icon),
        };
        let _ = SearchEngineFlag::Default;
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.upsert_search_engine(engine.clone()) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.upsert_search_engine(engine).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().upsert_search_engine(engine))
    })
}

unsafe extern "C" fn remove_search_engine(
    handle: *mut c_void,
    raw_id: KrSearchEngineId,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = SearchEngineId::from_raw(raw_id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.remove_search_engine(id) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.remove_search_engine(id).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().remove_search_engine(id))
    })
}

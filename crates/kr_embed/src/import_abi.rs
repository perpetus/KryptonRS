//! Browser data import sources and progress ABI slots.

#![expect(
    unsafe_code,
    reason = "reads size-checked import source and progress ABI descriptors"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrImportProgress, KrImportSource, KrImportSourceId, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT,
    KrResult_KR_OK, KrShellUI,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImageId, ImportSourceId},
    },
    model::onboarding::{ImportPhase, ImportProgress, ImportSource},
    state::store::Changes,
};

use crate::{
    abi_input::{Record, field, owned, status, variant},
    spike::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.upsert_import_source = Some(upsert_import_source);
    table.remove_import_source = Some(remove_import_source);
    table.set_import_progress = Some(set_import_progress);
}

unsafe extern "C" fn upsert_import_source(
    handle: *mut c_void,
    input: *const KrImportSource,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies at least the size prefix for the duration of the call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(raw_id), Some(items), Some(order), Some(name), Some(icon)) = (
            field!(record, KrImportSource, id),
            field!(record, KrImportSource, items),
            field!(record, KrImportSource, order),
            field!(record, KrImportSource, name),
            field!(record, KrImportSource, icon),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(id) = ImportSourceId::from_raw(raw_id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The name descriptor refers to live host memory for this call.
        let Some(name) = (unsafe { owned(name) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        const KNOWN_ITEMS: u32 = (1 << 5) - 1;
        let source = ImportSource {
            id,
            items: Flags::from_bits(items & KNOWN_ITEMS),
            order,
            name,
            icon: ImageId::from_raw(icon),
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.upsert_import_source(source.clone()) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.upsert_import_source(source).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().upsert_import_source(source))
    })
}

unsafe extern "C" fn remove_import_source(
    handle: *mut c_void,
    raw_id: KrImportSourceId,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = ImportSourceId::from_raw(raw_id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.remove_import_source(id) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.remove_import_source(id).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().remove_import_source(id))
    })
}

unsafe extern "C" fn set_import_progress(
    handle: *mut c_void,
    input: *const KrImportProgress,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies at least the size prefix for the duration of the call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(raw_source), Some(raw_state), Some(raw_fraction)) = (
            field!(record, KrImportProgress, source),
            field!(record, KrImportProgress, state),
            field!(record, KrImportProgress, fraction),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(phase) = variant(
            raw_state,
            &[
                ImportPhase::Idle,
                ImportPhase::Running,
                ImportPhase::Succeeded,
                ImportPhase::Failed,
            ],
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let fraction = (raw_fraction.is_finite() && (0.0..=1.0).contains(&raw_fraction))
            .then_some(raw_fraction);
        let progress = ImportProgress {
            source: ImportSourceId::from_raw(raw_source),
            phase,
            fraction,
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.set_import_progress(progress) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_import_progress(progress)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().set_import_progress(progress))
    })
}

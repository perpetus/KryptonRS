//! Incremental download records from the browser.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed download records and their ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrDownload, KrDownloadId, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI, KrStr,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{DownloadId, ImageId},
    },
    model::{
        downloads::{Download, DownloadState},
        library_history::DownloadFileGroup,
    },
};

use crate::{
    abi_input::{Record, field, owned, variant},
    catalog_abi::publish,
    spike::with_result,
};

const EMPTY: KrStr = KrStr {
    data: std::ptr::null(),
    size: 0,
};

pub(super) fn install(ui: &mut KrShellUI) {
    ui.upsert_download = Some(upsert);
    ui.remove_download = Some(remove);
}

unsafe extern "C" fn upsert(handle: *mut c_void, input: *const KrDownload) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(download) = (unsafe { read_download(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.upsert_download(download))
    })
}

extern "C" fn remove(handle: *mut c_void, id: KrDownloadId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = DownloadId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.remove_download(id))
    })
}

unsafe fn read_download(input: *const KrDownload) -> Option<Download> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let progress = field!(row, KrDownload, progress)?;
    if !progress.is_finite() {
        return None;
    }
    let group = field!(row, KrDownload, file_group).unwrap_or_default();
    Some(Download {
        id: DownloadId::from_raw(field!(row, KrDownload, id)?)?,
        state: variant(
            field!(row, KrDownload, state)?,
            &[
                DownloadState::InProgress,
                DownloadState::Paused,
                DownloadState::Complete,
                DownloadState::Cancelled,
                DownloadState::Failed,
            ],
        )?,
        flags: Flags::from_bits(field!(row, KrDownload, flags)?),
        progress,
        // SAFETY: These descriptors refer to host storage valid during the call.
        file_name: unsafe { owned(field!(row, KrDownload, file_name)?) }?,
        // SAFETY: These descriptors refer to host storage valid during the call.
        status: unsafe { owned(field!(row, KrDownload, status)?) }?,
        icon: ImageId::from_raw(field!(row, KrDownload, icon)?),
        // SAFETY: An appended string, if present, has the same call lifetime.
        file_path: unsafe { owned(field!(row, KrDownload, file_path).unwrap_or(EMPTY)) }?,
        file_group: variant(
            group,
            &[
                DownloadFileGroup::Other,
                DownloadFileGroup::Image,
                DownloadFileGroup::Video,
                DownloadFileGroup::Audio,
                DownloadFileGroup::Document,
                DownloadFileGroup::Archive,
                DownloadFileGroup::App,
            ],
        )
        .unwrap_or_default(),
        time_ms: field!(row, KrDownload, time_ms).unwrap_or_default(),
        // SAFETY: An appended string, if present, has the same call lifetime.
        source_host: unsafe { owned(field!(row, KrDownload, source_host).unwrap_or(EMPTY)) }?,
    })
}

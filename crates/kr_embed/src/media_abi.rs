//! Incremental playback and capture records from the browser.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed media records and their ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrMediaId, KrMediaSession, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImageId, MediaId, TabId},
    },
    model::media::MediaSession,
};

use crate::{
    abi_input::{Record, field, owned},
    catalog_abi::publish,
    spike::with_result,
};

pub(super) fn install(ui: &mut KrShellUI) {
    ui.upsert_media_session = Some(upsert);
    ui.remove_media_session = Some(remove);
}

unsafe extern "C" fn upsert(handle: *mut c_void, input: *const KrMediaSession) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(session) = (unsafe { read_session(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let id = session.id;
            crate::catalog_abi::publish_then(
                shell,
                move |store| store.upsert_media_session(session),
                move |session, cx| session.schedule_media_reveal(id, cx),
            )
        }
        #[cfg(not(feature = "embed-shell"))]
        publish(shell, move |store| store.upsert_media_session(session))
    })
}

extern "C" fn remove(handle: *mut c_void, id: KrMediaId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = MediaId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.remove_media_session(id))
    })
}

unsafe fn read_session(input: *const KrMediaSession) -> Option<MediaSession> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let position = field!(row, KrMediaSession, position)?;
    let duration = field!(row, KrMediaSession, duration)?;
    let playback_rate = field!(row, KrMediaSession, playback_rate)?;
    if !position.is_finite()
        || !duration.is_finite()
        || !playback_rate.is_finite()
        || duration < 0.0
    {
        return None;
    }
    Some(MediaSession {
        id: MediaId::from_raw(field!(row, KrMediaSession, id)?)?,
        tab: Some(TabId::from_raw(field!(row, KrMediaSession, tab)?)?),
        flags: Flags::from_bits(field!(row, KrMediaSession, flags)?),
        // SAFETY: The host keeps the title readable for this call.
        title: unsafe { owned(field!(row, KrMediaSession, title)?) }?,
        // SAFETY: The host keeps the artist readable for this call.
        artist: unsafe { owned(field!(row, KrMediaSession, artist)?) }?,
        icon: ImageId::from_raw(field!(row, KrMediaSession, icon)?),
        position,
        duration,
        playback_rate,
    })
}

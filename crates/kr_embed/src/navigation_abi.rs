//! Navigation, progress and toolbar-action publications from the browser.

#![expect(unsafe_code, reason = "reads sized navigation and action ABI payloads")]

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

#[cfg(feature = "embed-shell")]
use kr_abi_types::KrResult_KR_OK;
use kr_abi_types::{
    KrAction, KrLoadProgress, KrNavState, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI,
};
#[cfg(feature = "embed-shell")]
use kr_core::state::store::Changes;
use kr_core::{
    core::{
        color::Color,
        flags::Flags,
        ids::{ActionId, ImageId, TabId},
    },
    model::{
        actions::{Action, ActionKind},
        loading_progress::LoadProgressUpdate,
        mnemonic::parse_mnemonic,
        navigation::{NavState, SecurityLevel},
    },
};

use crate::{
    abi_input::{Record, field, owned, records, status, text},
    spike::{with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_nav_state = Some(set_nav_state);
    table.set_actions = Some(set_actions);
    table.set_load_progress = Some(set_load_progress);
}

unsafe extern "C" fn set_nav_state(handle: *mut c_void, input: *const KrNavState) {
    with_shell(handle, (), |shell| {
        // SAFETY: The host owns this payload and its strings for the call.
        if let Some(nav) = unsafe { read_nav(input) } {
            #[cfg(feature = "embed-shell")]
            shell.mutate_session_changes(move |store| store.set_nav(nav));
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().set_nav(nav);
            }
        }
    });
}

unsafe fn read_nav(input: *const KrNavState) -> Option<NavState> {
    // SAFETY: The host supplies a readable size prefix for the record.
    let record = unsafe { Record::new(input) }?;
    let security = match field!(record, KrNavState, security)? {
        1 => SecurityLevel::Secure,
        2 => SecurityLevel::Info,
        3 => SecurityLevel::Warning,
        4 => SecurityLevel::Dangerous,
        _ => SecurityLevel::None,
    };
    Some(NavState {
        can_go_back: field!(record, KrNavState, can_go_back)?,
        can_go_forward: field!(record, KrNavState, can_go_forward)?,
        is_loading: field!(record, KrNavState, is_loading)?,
        security,
        // SAFETY: The host keeps each string readable for the conversion.
        display_text: unsafe { owned(field!(record, KrNavState, display_text)?) }?,
        // SAFETY: The host keeps each string readable for the conversion.
        full_url: unsafe { owned(field!(record, KrNavState, full_url)?) }?,
    })
}

unsafe extern "C" fn set_load_progress(
    handle: *mut c_void,
    input: *const KrLoadProgress,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies a readable size prefix for the record.
        let Some(sample) = (unsafe { read_progress(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.set_load_progress(sample) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.set_load_progress(sample).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().set_load_progress(sample))
    })
}

unsafe fn read_progress(input: *const KrLoadProgress) -> Option<LoadProgressUpdate> {
    // SAFETY: The host owns the progress record for the call.
    let record = unsafe { Record::new(input) }?;
    let flags = field!(record, KrLoadProgress, flags)?;
    Some(LoadProgressUpdate {
        tab: TabId::from_raw(field!(record, KrLoadProgress, tab)?),
        navigation_id: field!(record, KrLoadProgress, navigation_id)?,
        progress: field!(record, KrLoadProgress, progress)?,
        enabled: flags & 1 != 0,
        loading: flags & 2 != 0,
        same_document: flags & 4 != 0,
    })
}

unsafe extern "C" fn set_actions(
    handle: *mut c_void,
    input: *const KrAction,
    count: usize,
    stride: usize,
) {
    with_shell(handle, (), |shell| {
        let minimum = offset_of!(KrAction, progress) + size_of::<f32>();
        // SAFETY: The host supplies the rows and owns the referenced strings for the call.
        let Some(rows) = (unsafe { records(input, count, stride, minimum) }) else {
            return;
        };
        let actions = rows
            .map(|row| {
                // SAFETY: The host owns the strings referenced by the validated row.
                unsafe { read_action(&row?) }
            })
            .collect::<Option<Vec<_>>>();
        if let Some(actions) = actions {
            #[cfg(feature = "embed-shell")]
            {
                shell.snapshot_mut().record_actions(&actions);
                shell.mutate_session_changes(move |store| store.set_actions(actions));
            }
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().set_actions(actions);
            }
        }
    });
}

unsafe fn read_action(record: &Record<'_, KrAction>) -> Option<Action> {
    let kind = match field!(record, KrAction, kind)? {
        0 => ActionKind::Page,
        1 => ActionKind::SiteSetting,
        2 => ActionKind::Extension,
        3 => ActionKind::Pinned,
        4 => ActionKind::Toolbar,
        5 => ActionKind::SiteTools,
        6 => ActionKind::CopyLink,
        7 => ActionKind::Translate,
        8 => ActionKind::Dictation,
        9 => ActionKind::ZoomReset,
        _ => return None,
    };
    let label = |value| {
        // SAFETY: The descriptors refer to call-scoped host strings.
        let value = unsafe { text(value) }?;
        Some(
            if matches!(kind, ActionKind::Page | ActionKind::Extension) {
                value.to_owned()
            } else {
                parse_mnemonic(value).text.into_owned()
            },
        )
    };
    let progress = field!(record, KrAction, progress)?;
    Some(Action {
        id: ActionId::from_raw(field!(record, KrAction, id)?)?,
        kind,
        flags: Flags::from_bits(field!(record, KrAction, flags)?),
        label: label(field!(record, KrAction, label)?)?,
        tooltip: label(field!(record, KrAction, tooltip)?)?,
        icon: ImageId::from_raw(field!(record, KrAction, icon)?),
        // SAFETY: The host keeps the glyph's string bytes live through conversion.
        glyph: unsafe { owned(field!(record, KrAction, glyph)?) }?,
        // SAFETY: The host keeps the badge's string bytes live through conversion.
        badge: unsafe { owned(field!(record, KrAction, badge)?) }?,
        badge_color: Color(field!(record, KrAction, badge_color)?),
        badge_text_color: Color(field!(record, KrAction, badge_text_color).unwrap_or_default()),
        progress: (progress >= 0.0).then_some(progress),
    })
}

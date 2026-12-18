//! Incremental task and permission publication from the browser.

#![expect(
    unsafe_code,
    reason = "reads sized browser-tool records and borrowed ABI strings"
)]

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

#[cfg(not(feature = "embed-shell"))]
use kr_abi_types::KrResult_KR_ERR_UNSUPPORTED;
#[cfg(feature = "embed-shell")]
use kr_abi_types::KrResult_KR_OK;
use kr_abi_types::{
    KrBrowserTask, KrPermissionPrompt, KrPermissionRequest, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI, KrSitePermission, KrStr,
};
#[cfg(feature = "embed-shell")]
use kr_core::state::store::Changes;
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImageId, PermissionId, TaskId},
    },
    model::browser_tools::{
        BrowserTask, PermissionKind, PermissionPrompt, PermissionRequest, PermissionSetting,
        SitePermission, TaskCategory,
    },
    state::browser_tools::PermissionsState,
};

use crate::{
    abi_input::{Record, field, owned, records, rect, status, text, variant},
    spike::{with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_task_manager = Some(show_task_manager);
    table.upsert_task = Some(upsert_task);
    table.remove_task = Some(remove_task);
    table.show_site_permissions = Some(show_site_permissions);
    table.dismiss_site_permissions = Some(dismiss_site_permissions);
    table.upsert_site_permission = Some(upsert_site_permission);
    table.remove_site_permission = Some(remove_site_permission);
    table.show_permission_prompt = Some(show_permission_prompt);
    table.dismiss_permission_prompt = Some(dismiss_permission_prompt);
}

extern "C" fn show_task_manager(handle: *mut c_void) -> KrResult {
    with_result(handle, |shell| {
        #[cfg(feature = "embed-shell")]
        {
            shell.defer_session(|session, cx| {
                session.show_task_manager(cx);
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _unused = shell;
            KrResult_KR_ERR_UNSUPPORTED
        }
    })
}

extern "C" fn show_site_permissions(handle: *mut c_void, origin: KrStr) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The browser owns the origin during this call.
        let Some(value) = (unsafe { text(origin) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let owned = value.to_owned();
            shell.defer_session(move |session, cx| {
                session.show_site_permissions(owned, cx);
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _unused = (shell, value);
            KrResult_KR_ERR_UNSUPPORTED
        }
    })
}

extern "C" fn dismiss_site_permissions(handle: *mut c_void) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        shell.defer_session(|session, cx| {
            session.dismiss_site_permissions(cx);
        });
        #[cfg(not(feature = "embed-shell"))]
        let _unused = shell;
    });
}

unsafe extern "C" fn upsert_task(handle: *mut c_void, input: *const KrBrowserTask) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the task record and its strings for the call.
        let Some(value) = (unsafe { read_task(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let deferred_value = value.clone();
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.upsert_task(value) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.upsert_task(deferred_value).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().upsert_task(value))
    })
}

unsafe fn read_task(input: *const KrBrowserTask) -> Option<BrowserTask> {
    // SAFETY: The host supplies the readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let cpu = field!(row, KrBrowserTask, cpu_percent)?;
    if !cpu.is_finite() || cpu < -1.0 {
        return None;
    }
    Some(BrowserTask {
        id: TaskId::from_raw(field!(row, KrBrowserTask, id)?)?,
        process_id: field!(row, KrBrowserTask, process_id)?,
        category: variant(
            field!(row, KrBrowserTask, category)?,
            &[
                TaskCategory::Tab,
                TaskCategory::Extension,
                TaskCategory::Browser,
            ],
        )?,
        // SAFETY: The host keeps the title live for conversion.
        title: unsafe { owned(field!(row, KrBrowserTask, title)?) }?,
        // SAFETY: The host keeps the profile name live for conversion.
        profile: unsafe { owned(field!(row, KrBrowserTask, profile)?) }?,
        icon: ImageId::from_raw(field!(row, KrBrowserTask, icon)?),
        memory_bytes: field!(row, KrBrowserTask, memory_bytes)?,
        network_bytes_per_second: field!(row, KrBrowserTask, network_bytes_per_second)?,
        cpu_percent: (cpu >= 0.0).then_some(cpu),
        can_end: field!(row, KrBrowserTask, can_end)?,
    })
}

extern "C" fn remove_task(handle: *mut c_void, id: u64) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = TaskId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(move |store, _| match store.remove_task(id) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.remove_task(id).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().remove_task(id))
    })
}

unsafe extern "C" fn upsert_site_permission(
    handle: *mut c_void,
    input: *const KrSitePermission,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The permission record and its strings are call-scoped.
        let Some(value) = (unsafe { read_permission(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let deferred_value = value.clone();
            if let Some(result) =
                shell.try_mutate_session(|store, _| match store.upsert_site_permission(value) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .upsert_site_permission(deferred_value)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().upsert_site_permission(value))
    })
}

unsafe fn read_permission(input: *const KrSitePermission) -> Option<SitePermission> {
    // SAFETY: The host provides a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    Some(SitePermission {
        id: PermissionId::from_raw(field!(row, KrSitePermission, id)?)?,
        // SAFETY: The host keeps the origin live through conversion.
        origin: unsafe { owned(field!(row, KrSitePermission, origin)?) }?,
        // SAFETY: The host keeps the label live through conversion.
        label: unsafe { owned(field!(row, KrSitePermission, label)?) }?,
        // SAFETY: The host keeps the description live through conversion.
        description: unsafe { owned(field!(row, KrSitePermission, description)?) }?,
        kind: permission_kind(field!(row, KrSitePermission, kind)?)?,
        setting: variant(
            field!(row, KrSitePermission, setting)?,
            &[
                PermissionSetting::Default,
                PermissionSetting::Allow,
                PermissionSetting::Block,
                PermissionSetting::Ask,
                PermissionSetting::Session,
            ],
        )?,
        allowed_settings: Flags::from_bits(field!(row, KrSitePermission, allowed_settings)?),
        managed: field!(row, KrSitePermission, managed)?,
    })
}

fn permission_kind(raw: u32) -> Option<PermissionKind> {
    use PermissionKind as Kind;
    variant(
        raw,
        &[
            Kind::Other,
            Kind::Location,
            Kind::Camera,
            Kind::Microphone,
            Kind::Notifications,
            Kind::Clipboard,
            Kind::Popups,
            Kind::Sound,
            Kind::AutomaticDownloads,
            Kind::Usb,
            Kind::Bluetooth,
            Kind::Serial,
        ],
    )
}

extern "C" fn remove_site_permission(handle: *mut c_void, id: u64) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = PermissionId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) =
                shell.try_mutate_session(move |store, _| match store.remove_site_permission(id) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                })
            {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store.remove_site_permission(id).unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().remove_site_permission(id))
    })
}

unsafe extern "C" fn show_permission_prompt(
    handle: *mut c_void,
    input: *const KrPermissionPrompt,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the prompt, its request array and strings for this call.
        let Some(prompt) = (unsafe { read_prompt(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if PermissionsState::default()
            .set_prompt(prompt.clone())
            .is_err()
        {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        #[cfg(feature = "embed-shell")]
        {
            shell.defer_session(move |session, cx| {
                let _ignored = session.show_permission_prompt(prompt, cx);
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _unused = (shell, prompt);
            // The host clears its pending request and opens its own permission UI.
            KrResult_KR_ERR_UNSUPPORTED
        }
    })
}

unsafe fn read_prompt(input: *const KrPermissionPrompt) -> Option<PermissionPrompt> {
    // SAFETY: The host supplies the readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let count = field!(row, KrPermissionPrompt, request_count)?;
    if !(1..=16).contains(&count) {
        return None;
    }
    let data = field!(row, KrPermissionPrompt, requests)?;
    let stride = field!(row, KrPermissionPrompt, request_size)?;
    let minimum = offset_of!(KrPermissionRequest, label) + size_of::<KrStr>();
    // SAFETY: The host owns the nested request records through this callback.
    let requests = unsafe { records(data, count, stride, minimum) }?;
    let requests = requests
        .map(|request| {
            let request = request?;
            Some(PermissionRequest {
                kind: permission_kind(field!(request, KrPermissionRequest, kind)?)?,
                // SAFETY: The host owns each request label through conversion.
                label: unsafe { owned(field!(request, KrPermissionRequest, label)?) }?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PermissionPrompt {
        id: field!(row, KrPermissionPrompt, request_id)?,
        // SAFETY: The host owns the origin strings and message through conversion.
        origin: unsafe { owned(field!(row, KrPermissionPrompt, origin)?) }?,
        // SAFETY: The host owns the embedding origin through conversion.
        embedding_origin: unsafe { owned(field!(row, KrPermissionPrompt, embedding_origin)?) }?,
        // SAFETY: The host owns the message through conversion.
        message: unsafe { owned(field!(row, KrPermissionPrompt, message)?) }?,
        requests,
        anchor: rect(field!(row, KrPermissionPrompt, anchor)?)?,
        allow_once: field!(row, KrPermissionPrompt, allow_once)?,
        allow_always: field!(row, KrPermissionPrompt, allow_always)?,
    })
}

extern "C" fn dismiss_permission_prompt(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        shell.mutate_session_changes(move |store| store.dismiss_permission_prompt(id));
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell.store.borrow_mut().dismiss_permission_prompt(id);
        }
    });
}

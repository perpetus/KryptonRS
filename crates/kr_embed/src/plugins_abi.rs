//! Plugins that the assistant wrote for the user, as the browser hands them
//! over.
#![expect(
    unsafe_code,
    reason = "reads size-prefixed records and calls the host's visitor"
)]

use std::{ffi::c_void, mem::size_of, rc::Rc};

use gpui::{Keystroke, Modifiers};
use kr_abi_types::{
    KrPluginDraft, KrPluginFile, KrPluginManifest, KrPluginVisitor, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellUI,
    KrStr,
};
use kr_shell::{Draft, DraftAsset};

use crate::{
    abi_input::{Record, bytes, field, owned, records},
    browser_abi::borrow_str,
    shell::{with_result, with_shell},
};

/// More than any plugin may have, so that a wrong size can't ask for memory.
const MOST_BYTES: usize = 32 << 20;

/// What a plugin may hold, for whoever writes one without seeing this code.
const GUIDE: &str = include_str!("../../../assets/plugin-sdk/guide.md");

pub(super) fn install(table: &mut KrShellUI) {
    table.submit_plugin_draft = Some(submit_plugin_draft);
    table.visit_written_plugins = Some(visit_written_plugins);
    table.plugin_guide = Some(plugin_guide);
    table.plugin_key = Some(plugin_key);
}

fn read_file(record: &Record<'_, KrPluginFile>) -> Option<DraftAsset> {
    let data = field!(record, KrPluginFile, data)?;
    let size = field!(record, KrPluginFile, size)?;
    if size > MOST_BYTES {
        return None;
    }
    Some(DraftAsset {
        // SAFETY: The caller keeps the record's text readable.
        name: unsafe { owned(field!(record, KrPluginFile, name)?) }?,
        // SAFETY: The caller keeps `size` bytes at `data` readable.
        bytes: unsafe { bytes(data, size) }?.to_vec(),
    })
}

fn read_draft(record: &Record<'_, KrPluginDraft>) -> Option<Draft> {
    // SAFETY: The caller keeps the files readable.
    let files = unsafe {
        records(
            field!(record, KrPluginDraft, files)?,
            field!(record, KrPluginDraft, file_count)?,
            field!(record, KrPluginDraft, file_size)?,
            size_of::<KrPluginFile>(),
        )
    }?;
    Some(Draft {
        request: field!(record, KrPluginDraft, id).filter(|id| *id != 0)?,
        // SAFETY: The caller keeps the text readable.
        json: unsafe { owned(field!(record, KrPluginDraft, manifest)?) }?,
        assets: files
            .map(|file| read_file(&file?))
            .collect::<Option<Vec<_>>>()?,
    })
}

unsafe extern "C" fn submit_plugin_draft(
    handle: *mut c_void,
    draft: *const KrPluginDraft,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let Some(draft) = unsafe { Record::new(draft) }.and_then(|record| read_draft(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let browser = Rc::clone(&shell.host);
        if !browser.takes_plugin_drafts() {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        let id = draft.request;
        let decided = Rc::clone(&browser);
        shell.queue_catalog_update(move |session, cx| {
            session.submit_plugin_draft(
                draft,
                move |result, cx| browser.report_plugin_check(id, &result, cx),
                move |id, decision, cx| decided.report_plugin_decision(id, decision, cx),
                cx,
            );
        });
        KrResult_KR_OK
    })
}

unsafe extern "C" fn visit_written_plugins(
    handle: *mut c_void,
    visit: KrPluginVisitor,
    context: *mut c_void,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(visit) = visit else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(plugins) =
            shell.try_update_catalog(|session, cx| session.installed_plugin_drafts(cx))
        else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        for plugin in plugins {
            let record = KrPluginManifest {
                struct_size: size_of::<KrPluginManifest>(),
                id: borrow_str(&plugin.id),
                manifest: borrow_str(&plugin.json),
            };
            // SAFETY: The record and its texts outlive the call.
            unsafe { visit(context, &raw const record) };
        }
        KrResult_KR_OK
    })
}

unsafe extern "C" fn plugin_guide(_: *mut c_void) -> KrStr {
    borrow_str(GUIDE)
}

unsafe extern "C" fn plugin_key(handle: *mut c_void, key: u32, shift: bool) -> bool {
    with_shell(handle, false, |shell| {
        let Some(key) = u8::try_from(key)
            .ok()
            .filter(u8::is_ascii_alphanumeric)
            .map(|key| char::from(key.to_ascii_lowercase()).to_string())
        else {
            return false;
        };
        let key = Keystroke {
            modifiers: Modifiers {
                control: true,
                alt: true,
                shift,
                ..Modifiers::default()
            },
            key,
            ..Keystroke::default()
        };
        shell
            .try_update_catalog(|session, cx| session.handle_plugin_shortcut(&key, cx))
            .unwrap_or(false)
    })
}

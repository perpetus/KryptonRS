//! Browser publications of the page styling draft and native picker result.
#![expect(
    unsafe_code,
    reason = "copies versioned records and strings from the host ABI"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrBoost, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED,
    KrResult_KR_OK, KrShellUI, KrStr,
};
use kr_core::{
    core::{color::Color, ids::TabId},
    model::{
        boost::{BoostAppearance, BoostDraft, BoostFont, BoostLetterCase, valid_boost},
        routing::RoutingMatch,
    },
};

use crate::{
    abi_input::{Record, field, owned, variant},
    spike::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_boost_editor = Some(show_boost_editor);
}

unsafe extern "C" fn show_boost_editor(handle: *mut c_void, value: *const KrBoost) -> KrResult {
    log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI open requested");
    let result = with_result(handle, |shell| {
        // Each refusal is logged: the host drops this result, so a silent
        // failure is otherwise indistinguishable from an editor that never asked.
        if !shell.host.can_edit_boost() {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI refused open: the browser has no edit_boost slot");
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        // SAFETY: the host keeps the size prefix and every reported field readable during the call.
        let Some(record) = (unsafe { Record::new(value) }) else {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI refused open: unreadable record");
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(draft) = read(&record) else {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI refused open: the draft failed validation");
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let serial = draft.serial;
        let tab = draft.tab;
        if !tab.is_some_and(|tab| shell.snapshot().has_tab(tab)) {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI refused serial {serial}: unknown tab {tab:?}");
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI queued serial {serial} for tab {tab:?}");
        shell.defer_session(move |session, cx| {
            if let Err(error) = session.show_boost_editor(draft, cx) {
                log::info!(target: "krypton_ui::popup_lifecycle", "boost: session refused serial {serial}: {error}");
            }
        });
        KrResult_KR_OK
    });
    if result != KrResult_KR_OK {
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: ABI open returned {result}");
    }
    result
}

fn read(record: &Record<'_, KrBoost>) -> Option<BoostDraft> {
    let mut draft = BoostDraft {
        id: field!(record, KrBoost, id)?,
        revision: field!(record, KrBoost, revision)?,
        serial: field!(record, KrBoost, serial)?,
        tab: TabId::from_raw(field!(record, KrBoost, tab)?),
        name: value_string(field!(record, KrBoost, name)?)?,
        pattern: value_string(field!(record, KrBoost, pattern)?)?,
        css: value_string(field!(record, KrBoost, css)?)?,
        zapped: value_string(field!(record, KrBoost, zapped)?)?,
        focused: value_string(field!(record, KrBoost, focused)?)?,
        background: Color(field!(record, KrBoost, background)?),
        foreground: Color(field!(record, KrBoost, foreground)?),
        accent: Color(field!(record, KrBoost, accent)?),
        font: BoostFont::from_index(usize::try_from(field!(record, KrBoost, font)?).ok()?)?,
        size: field!(record, KrBoost, size)?,
        letter_case: variant(
            field!(record, KrBoost, letter_case)?,
            &[
                BoostLetterCase::Site,
                BoostLetterCase::Uppercase,
                BoostLetterCase::Lowercase,
                BoostLetterCase::Capitalize,
            ],
        )?,
        appearance: variant(
            field!(record, KrBoost, appearance)?,
            &[
                BoostAppearance::Site,
                BoostAppearance::Light,
                BoostAppearance::Dark,
            ],
        )?,
        match_kind: variant(
            field!(record, KrBoost, match_)?,
            &[
                RoutingMatch::Domain,
                RoutingMatch::Contains,
                RoutingMatch::Exact,
                RoutingMatch::Regex,
            ],
        )?,
        enabled: field!(record, KrBoost, enabled)?,
        ..BoostDraft::default()
    };
    if let Some(palette_set) = field!(record, KrBoost, palette_set) {
        draft.contrast = field!(record, KrBoost, contrast)?;
        draft.brightness = field!(record, KrBoost, brightness)?;
        draft.saturation = field!(record, KrBoost, saturation)?;
        draft.palette_hue = field!(record, KrBoost, palette_hue)?;
        draft.palette_distance = field!(record, KrBoost, palette_distance)?;
        draft.secondary_rotation = field!(record, KrBoost, secondary_rotation)?;
        draft.invert_colors = field!(record, KrBoost, invert_colors)?;
        draft.color_enabled = field!(record, KrBoost, color_enabled)?;
        draft.auto_theme = field!(record, KrBoost, auto_theme)?;
        draft.palette_set = palette_set;
    } else {
        draft.color_enabled = draft.background.a() != 0 || draft.foreground.a() != 0;
    }
    valid_boost(&draft).then_some(draft)
}

fn value_string(value: KrStr) -> Option<String> {
    const MAX_BYTES: usize = 256 * 1024;
    if value.size > MAX_BYTES {
        return None;
    }
    // SAFETY: this descriptor came from the live, size-checked host record.
    unsafe { owned(value) }
}

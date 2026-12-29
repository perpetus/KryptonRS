//! Library sections, rows, history state and panel requests from the browser.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed Library records and their ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrImageId, KrLibraryHistoryState, KrLibraryItem, KrLibraryItemId, KrLibrarySectionState,
    KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrRoutingRule, KrShellUI, KrStr,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImageId, LibraryItemId, SpaceId},
    },
    model::{
        library::{LibraryCommand, LibraryItem, LibrarySection},
        routing::{RoutingDraft, RoutingMatch},
    },
    state::store::LibraryHistoryFlag,
};

use crate::{
    abi_input::{Record, field, owned, variant},
    catalog_abi::publish,
    shell::with_result,
};

/// Longest routing pattern the browser stores.
const PATTERN_MAX_BYTES: usize = 2048;

const EMPTY: KrStr = KrStr {
    data: std::ptr::null(),
    size: 0,
};

/// Sections in ABI order.
const SECTIONS: [LibrarySection; 6] = [
    LibrarySection::Media,
    LibrarySection::Downloads,
    LibrarySection::Boosts,
    LibrarySection::Spaces,
    LibrarySection::History,
    LibrarySection::Routing,
];

/// Commands in ABI order.
const COMMANDS: [LibraryCommand; 14] = [
    LibraryCommand::Open,
    LibraryCommand::Enable,
    LibraryCommand::Toggle,
    LibraryCommand::Remove,
    LibraryCommand::Create,
    LibraryCommand::MoreFromSite,
    LibraryCommand::ForgetSite,
    LibraryCommand::ClearDownloads,
    LibraryCommand::EditBoost,
    LibraryCommand::CopyBoost,
    LibraryCommand::OpenBackground,
    LibraryCommand::Disable,
    LibraryCommand::ShowInFolder,
    LibraryCommand::CopyFile,
];

/// Match kinds in ABI order.
const MATCHES: [RoutingMatch; 4] = [
    RoutingMatch::Domain,
    RoutingMatch::Contains,
    RoutingMatch::Exact,
    RoutingMatch::Regex,
];

pub(super) fn install(ui: &mut KrShellUI) {
    ui.show_library = Some(show);
    ui.dismiss_library = Some(dismiss);
    ui.set_library_section = Some(set_section);
    ui.upsert_library_item = Some(upsert);
    ui.remove_library_item = Some(remove);
    ui.set_library_history_state = Some(set_history_state);
    ui.confirm_library_command = Some(confirm);
    ui.show_routing_editor = Some(show_routing);
    ui.set_library_media_preview = Some(set_media_preview);
}

extern "C" fn show(handle: *mut c_void, section: u32) -> KrResult {
    with_result(handle, |shell| {
        let Some(section) = variant(section, &SECTIONS) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.defer_session(move |session, cx| {
            if let Err(error) = session.show_library(section, cx) {
                log::warn!("library: the browser's section can't open: {error}");
            }
        });
        KrResult_KR_OK
    })
}

extern "C" fn dismiss(handle: *mut c_void) -> KrResult {
    with_result(handle, |shell| {
        shell.defer_session(kr_shell::ShellSession::dismiss_library);
        KrResult_KR_OK
    })
}

unsafe extern "C" fn set_section(
    handle: *mut c_void,
    state: *const KrLibrarySectionState,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let Some((section, flags)) = (unsafe { Record::new(state) }).and_then(|record| {
            let flags = field!(record, KrLibrarySectionState, flags)?;
            let section = variant(field!(record, KrLibrarySectionState, section)?, &SECTIONS)?;
            Some((section, Flags::from_bits(flags)))
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.set_library_section(section, flags))
        })
    })
}

unsafe extern "C" fn upsert(
    handle: *mut c_void,
    item: *const KrLibraryItem,
    before: KrLibraryItemId,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(item) = (unsafe { read_item(item) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            store.upsert_library_item(item, LibraryItemId::from_raw(before))
        })
    })
}

extern "C" fn remove(handle: *mut c_void, id: KrLibraryItemId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = LibraryItemId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.remove_library_item(id))
    })
}

unsafe extern "C" fn set_history_state(
    handle: *mut c_void,
    state: *const KrLibraryHistoryState,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its string readable for this call.
        let Some((generation, flags, site)) = (unsafe { Record::new(state) }).and_then(|record| {
            let site = field!(record, KrLibraryHistoryState, site)?;
            Some((
                field!(record, KrLibraryHistoryState, generation)?,
                Flags::<LibraryHistoryFlag>::from_bits(field!(
                    record,
                    KrLibraryHistoryState,
                    flags
                )?),
                // SAFETY: The descriptor refers to host storage valid during the call.
                unsafe { owned(site) }?,
            ))
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.set_library_history_state(generation, flags, &site))
        })
    })
}

extern "C" fn confirm(
    handle: *mut c_void,
    section: u32,
    item: KrLibraryItemId,
    command: u32,
) -> KrResult {
    with_result(handle, |shell| {
        let (Some(section), Some(command)) =
            (variant(section, &SECTIONS), variant(command, &COMMANDS))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            store.confirm_library_command(section, LibraryItemId::from_raw(item), command)
        })
    })
}

extern "C" fn set_media_preview(
    handle: *mut c_void,
    item: KrLibraryItemId,
    image: KrImageId,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(item) = LibraryItemId::from_raw(item) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.set_media_preview_image(item, ImageId::from_raw(image)))
        })
    })
}

unsafe extern "C" fn show_routing(handle: *mut c_void, value: *const KrRoutingRule) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its pattern readable for this call.
        let Some(draft) = (unsafe { read_route(value) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.defer_session(move |session, cx| {
            if let Err(error) = session.show_routing_editor(draft, cx) {
                log::warn!("library: the browser's route can't open: {error}");
            }
        });
        KrResult_KR_OK
    })
}

unsafe fn read_item(input: *const KrLibraryItem) -> Option<LibraryItem> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let image = field!(row, KrLibraryItem, image)?;
    let text = |value: KrStr| {
        // SAFETY: These descriptors refer to host storage valid during the call.
        unsafe { owned(value) }
    };
    Some(LibraryItem {
        id: LibraryItemId::from_raw(field!(row, KrLibraryItem, id)?)?,
        section: variant(field!(row, KrLibraryItem, section)?, &SECTIONS)?,
        flags: Flags::from_bits(field!(row, KrLibraryItem, flags)?),
        title: text(field!(row, KrLibraryItem, title)?)?,
        subtitle: text(field!(row, KrLibraryItem, subtitle)?)?,
        group: text(field!(row, KrLibraryItem, group)?)?,
        image: ImageId::from_raw(image),
        time_ms: field!(row, KrLibraryItem, time_ms).unwrap_or_default(),
        site: text(field!(row, KrLibraryItem, site).unwrap_or(EMPTY))?,
        folder_key: text(field!(row, KrLibraryItem, folder_key).unwrap_or(EMPTY))?,
        folder_name: text(field!(row, KrLibraryItem, folder_name).unwrap_or(EMPTY))?,
        file_path: text(field!(row, KrLibraryItem, file_path).unwrap_or(EMPTY))?,
        opener: text(field!(row, KrLibraryItem, opener).unwrap_or(EMPTY))?,
    })
}

unsafe fn read_route(input: *const KrRoutingRule) -> Option<RoutingDraft> {
    // SAFETY: The host supplies a readable size prefix.
    let rule = unsafe { Record::new(input) }?;
    let new_tabs_only = field!(rule, KrRoutingRule, new_tabs_only)?;
    let pattern = field!(rule, KrRoutingRule, pattern)?;
    if pattern.size > PATTERN_MAX_BYTES {
        return None;
    }
    Some(RoutingDraft {
        id: field!(rule, KrRoutingRule, id)?,
        revision: field!(rule, KrRoutingRule, revision)?,
        serial: 0,
        // SAFETY: The descriptor refers to host storage valid during the call.
        pattern: unsafe { owned(pattern) }?,
        workspace: SpaceId::from_raw(field!(rule, KrRoutingRule, workspace)?),
        match_kind: variant(field!(rule, KrRoutingRule, match_)?, &MATCHES)?,
        enabled: field!(rule, KrRoutingRule, enabled)?,
        new_tabs_only,
    })
}

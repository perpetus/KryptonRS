//! Browser address interactions, suggestion snapshots and native focus requests.

#![expect(
    unsafe_code,
    reason = "copies sized address payloads and validates their nested arrays"
)]

use std::{ffi::c_void, mem::size_of, num::NonZeroU32};

use gpui::App;
#[cfg(not(feature = "embed-shell"))]
use kr_abi_types::KrResult_KR_ERR_UNSUPPORTED;
use kr_abi_types::{
    KrAddressEdit, KrNativeFocus, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK,
    KrShellUI, KrStr, KrSuggestion, KrSuggestionClassification,
};
#[cfg(feature = "embed-shell")]
use kr_core::state::store::Changes;
use kr_core::{
    core::{
        flags::Flags,
        ids::{ActionId, ImageId, TabId},
    },
    model::{
        address::{AddressSelection, address_text_length},
        suggestions::{Suggestion, SuggestionClassification, SuggestionKind},
        window::{AnchorTarget, Element},
    },
    state::store::{AddressEffects, AddressSubmitAction, FocusAddressPlan, LauncherAction, Store},
};

#[cfg(not(feature = "embed-shell"))]
use crate::reentrancy;
use crate::{
    abi_input::{Record, field, owned, records, status, variant},
    browser_abi::OwnedAddressState,
    spike::{Shell, with_live, with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.focus_address = Some(focus_address);
    table.set_address_text = Some(set_address_text);
    table.dismiss_address = Some(dismiss_address);
    table.set_suggestions = Some(set_suggestions);
    table.set_suggestion_snapshot = Some(set_suggestion_snapshot);
    table.set_suggestion_selection = Some(set_suggestion_selection);
    table.set_address_edit = Some(set_address_edit);
    table.open_launcher = Some(open_launcher);
    table.focus_native = Some(focus_native);
}

pub(super) fn snapshot_address_state(
    store: &Store,
    effects: &AddressEffects,
) -> Option<OwnedAddressState> {
    effects
        .notify_address_state
        .then(|| OwnedAddressState::from_snapshot(store.address_state()))
}

#[cfg(feature = "embed-shell")]
pub(super) fn schedule_effects(
    shell: &Shell,
    effects: AddressEffects,
    address_state: Option<OwnedAddressState>,
    cx: &mut App,
) {
    let id = shell.id;
    cx.defer(move |cx| {
        with_live(id, |live| {
            dispatch_effects(live, &effects, address_state.as_ref(), cx);
        });
    });
}

pub(super) fn dispatch_effects(
    shell: &Shell,
    effects: &AddressEffects,
    address_state: Option<&OwnedAddressState>,
    cx: &mut App,
) {
    match &effects.submit {
        AddressSubmitAction::None => {}
        AddressSubmitAction::AcceptSuggestionSnapshot {
            request,
            generation,
            index,
            disposition,
        } => shell
            .host
            .accept_suggestion_snapshot(cx, *request, *generation, *index, *disposition),
        AddressSubmitAction::AcceptSuggestion {
            request,
            index,
            disposition,
        } => shell
            .host
            .accept_suggestion(cx, *request, *index, *disposition),
        AddressSubmitAction::Navigate { text, disposition } => {
            shell.host.navigate(cx, text, *disposition);
        }
    }
    if let Some(request) = effects.cancel_suggestions {
        shell.host.cancel_suggestions(cx, request);
    }
    if let Some(state) = address_state {
        shell.host.address_state_changed(cx, state);
    }
    if let Some(query) = &effects.query_suggestions {
        shell.host.query_suggestions(cx, query.request, &query.text);
    }
    #[cfg(feature = "embed-shell")]
    let command_bar_open = shell.snapshot().command_bar_open;
    #[cfg(not(feature = "embed-shell"))]
    let command_bar_open = shell.store.borrow().command_bar().open;
    if effects.focus_page && !command_bar_open {
        shell.host.focus_page(cx);
    }
}

extern "C" fn focus_address(handle: *mut c_void, select_all: bool) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        {
            let generation = shell.address_focus_generation(false);
            let supports_snapshots = shell.host.supports_suggestion_snapshots();
            shell.mutate_session(
                move |store, _| match store.focus_address(select_all, supports_snapshots) {
                    FocusAddressPlan::Defer => {
                        let pending =
                            generation.and_then(|value| store.queue_automatic_address_focus(value));
                        (Changes::EMPTY, (pending, None))
                    }
                    FocusAddressPlan::Immediate(effects) => {
                        let state = snapshot_address_state(store, &effects);
                        (effects.changes, (None, Some((effects, state))))
                    }
                },
                |shell, (pending, deferred), cx| {
                    if let Some(pending) = pending {
                        shell.defer_address_focus(pending);
                    }
                    if let Some((effects, state)) = deferred {
                        schedule_effects(shell, effects, state, cx);
                    }
                },
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let mut store = shell.store.borrow_mut();
            match store.focus_address(select_all, shell.host.supports_suggestion_snapshots()) {
                FocusAddressPlan::Defer => {
                    let pending = shell
                        .address_focus_generation(false)
                        .and_then(|generation| store.queue_automatic_address_focus(generation));
                    drop(store);
                    if let Some(pending) = pending {
                        shell.defer_address_focus(pending);
                    }
                }
                FocusAddressPlan::Immediate(effects) => {
                    let state = snapshot_address_state(&store, &effects);
                    drop(store);
                    let shell_id = shell.id;
                    reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                        with_live(shell_id, |live| {
                            dispatch_effects(live, &effects, state.as_ref(), cx);
                        });
                    });
                }
            }
        }
    });
}

extern "C" fn set_address_text(handle: *mut c_void, value: KrStr, select_all: bool) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the text live during the call.
        let Some(text) = (unsafe { owned(value) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            shell.snapshot_mut().record_command_bar_open(true);
            shell.mutate_session(
                move |store, _| {
                    let effects = store.set_address_text(text, select_all);
                    let state = snapshot_address_state(store, &effects);
                    (effects.changes, (effects, state))
                },
                |shell, (effects, state), cx| schedule_effects(shell, effects, state, cx),
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let mut store = shell.store.borrow_mut();
            let effects = store.set_address_text(text, select_all);
            let state = snapshot_address_state(&store, &effects);
            drop(store);
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                with_live(shell_id, |live| {
                    dispatch_effects(live, &effects, state.as_ref(), cx);
                });
            });
        }
        KrResult_KR_OK
    })
}

extern "C" fn dismiss_address(handle: *mut c_void) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        {
            shell.snapshot_mut().record_command_bar_open(false);
            shell.mutate_session(
                move |store, _| {
                    let effects = store.dismiss_address();
                    let state = snapshot_address_state(store, &effects);
                    (effects.changes, (effects, state))
                },
                |shell, (effects, state), cx| schedule_effects(shell, effects, state, cx),
            );
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let mut store = shell.store.borrow_mut();
            let effects = store.dismiss_address();
            let state = snapshot_address_state(&store, &effects);
            drop(store);
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                with_live(shell_id, |live| {
                    dispatch_effects(live, &effects, state.as_ref(), cx);
                });
            });
        }
    });
}

extern "C" fn open_launcher(handle: *mut c_void) {
    with_shell(handle, (), |shell| {
        let supports_snapshots = shell.host.supports_suggestion_snapshots();
        #[cfg(feature = "embed-shell")]
        shell.mutate_session(
            move |store, _| {
                let outcome = store.open_launcher(supports_snapshots);
                let state = snapshot_address_state(store, &outcome.address);
                (outcome.address.changes, (outcome, state))
            },
            |shell, (outcome, state), cx| {
                schedule_effects(shell, outcome.address, state, cx);
                match outcome.action {
                    LauncherAction::None => {}
                    LauncherAction::NewTab | LauncherAction::OpenAgentChatOrNewTab => {
                        let shell_id = shell.id;
                        cx.defer(move |cx| with_live(shell_id, |live| live.host.new_tab(cx)));
                    }
                }
            },
        );
        #[cfg(not(feature = "embed-shell"))]
        {
            let mut store = shell.store.borrow_mut();
            let outcome = store.open_launcher(supports_snapshots);
            let state = snapshot_address_state(&store, &outcome.address);
            drop(store);
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                with_live(shell_id, |live| {
                    dispatch_effects(live, &outcome.address, state.as_ref(), cx);
                    match outcome.action {
                        LauncherAction::None => {}
                        LauncherAction::NewTab | LauncherAction::OpenAgentChatOrNewTab => {
                            live.host.new_tab(cx);
                        }
                    }
                });
            });
        }
    });
}

unsafe extern "C" fn set_address_edit(
    handle: *mut c_void,
    input: *const KrAddressEdit,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies a readable size prefix.
        let Some(row) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(request), Some(revision), Some(value), Some(start), Some(end)) = (
            field!(row, KrAddressEdit, request_id),
            field!(row, KrAddressEdit, edit_revision),
            field!(row, KrAddressEdit, text),
            field!(row, KrAddressEdit, selection_start),
            field!(row, KrAddressEdit, selection_end),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the edit text readable until this callback returns.
        let Some(text) = (unsafe { owned(value) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let selection = AddressSelection {
            start,
            end,
            composing: false,
        };
        let request = NonZeroU32::new(request);
        #[cfg(feature = "embed-shell")]
        {
            let deferred_text = text.clone();
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.set_address_edit(request, revision, text, selection) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            if address_text_length(deferred_text.as_bytes(), Some(selection)).is_none() {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_address_edit(request, revision, deferred_text, selection)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(
            shell
                .store
                .borrow_mut()
                .set_address_edit(request, revision, text, selection),
        )
    })
}

unsafe extern "C" fn set_suggestions(
    handle: *mut c_void,
    request: u32,
    input: *const KrSuggestion,
    count: usize,
    stride: usize,
) {
    with_shell(handle, (), |shell| {
        let Some(request) = NonZeroU32::new(request) else {
            return;
        };
        // SAFETY: The host owns these rows and their nested data through conversion.
        let Some(suggestions) = (unsafe { read_suggestions(input, count, stride) }) else {
            return;
        };
        #[cfg(feature = "embed-shell")]
        shell.mutate_session_changes(move |store| store.set_suggestions(request, suggestions));
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell
                .store
                .borrow_mut()
                .set_suggestions(request, suggestions);
        }
    });
}

unsafe extern "C" fn set_suggestion_snapshot(
    handle: *mut c_void,
    request: u32,
    generation: u64,
    input: *const KrSuggestion,
    count: usize,
    stride: usize,
) -> KrResult {
    with_result(handle, |shell| {
        if generation == 0 || !shell.host.supports_suggestion_snapshots() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        // SAFETY: The host owns these rows and their nested data through conversion.
        let Some(suggestions) = (unsafe { read_suggestions(input, count, stride) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if let Some(request) = NonZeroU32::new(request) {
            #[cfg(feature = "embed-shell")]
            shell.mutate_session_changes(move |store| {
                store.set_suggestion_snapshot(request, generation, suggestions)
            });
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().set_suggestion_snapshot(
                    request,
                    generation,
                    suggestions,
                );
            }
        }
        KrResult_KR_OK
    })
}

extern "C" fn set_suggestion_selection(
    handle: *mut c_void,
    request: u32,
    generation: u64,
    index: usize,
) -> KrResult {
    with_result(handle, |shell| {
        let selected = (index != usize::MAX).then_some(index);
        let request = NonZeroU32::new(request);
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(move |store, _| {
                match store.set_suggestion_selection(request, generation, selected) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_suggestion_selection(request, generation, selected)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(
            shell
                .store
                .borrow_mut()
                .set_suggestion_selection(request, generation, selected),
        )
    })
}

unsafe fn read_suggestions(
    input: *const KrSuggestion,
    count: usize,
    stride: usize,
) -> Option<Vec<Suggestion>> {
    let minimum = std::mem::offset_of!(KrSuggestion, icon) + size_of::<u64>();
    // SAFETY: The host owns these rows and their nested data through conversion.
    let rows = unsafe { records(input, count, stride, minimum) }?;
    rows.map(|row| {
        // SAFETY: The host owns both strings and classification arrays referenced by each row.
        unsafe { read_suggestion(&row?) }
    })
    .collect()
}

unsafe fn read_suggestion(row: &Record<'_, KrSuggestion>) -> Option<Suggestion> {
    let kind = variant(
        field!(row, KrSuggestion, kind)?,
        &[
            SuggestionKind::Url,
            SuggestionKind::Search,
            SuggestionKind::History,
            SuggestionKind::Bookmark,
            SuggestionKind::OpenTab,
            SuggestionKind::Bang,
            SuggestionKind::Command,
        ],
    )?;
    let flags = field!(row, KrSuggestion, flags)?;
    // SAFETY: The host owns the strings through conversion.
    let contents = unsafe { owned(field!(row, KrSuggestion, contents)?) }?;
    // SAFETY: The host owns the description through conversion.
    let description = unsafe { owned(field!(row, KrSuggestion, description)?) }?;
    // SAFETY: Each optional array is backed by browser call-scoped storage.
    let contents_class = unsafe {
        classes(
            field!(row, KrSuggestion, contents_class).unwrap_or_default(),
            field!(row, KrSuggestion, contents_class_count).unwrap_or_default(),
            field!(row, KrSuggestion, contents_class_stride).unwrap_or_default(),
            &contents,
        )
    }?;
    // SAFETY: Each optional array is backed by browser call-scoped storage.
    let description_class = unsafe {
        classes(
            field!(row, KrSuggestion, description_class).unwrap_or_default(),
            field!(row, KrSuggestion, description_class_count).unwrap_or_default(),
            field!(row, KrSuggestion, description_class_stride).unwrap_or_default(),
            &description,
        )
    }?;
    Some(Suggestion {
        kind,
        contents,
        description,
        icon: ImageId::from_raw(field!(row, KrSuggestion, icon)?),
        is_default: flags & 1 != 0,
        deletable: flags & 2 != 0,
        selected: flags & 4 != 0,
        rich_image: flags & 8 != 0,
        tab_switch: flags & 16 != 0,
        contents_class,
        description_class,
    })
}

unsafe fn classes(
    input: *const KrSuggestionClassification,
    count: usize,
    stride: usize,
    text: &str,
) -> Option<Vec<SuggestionClassification>> {
    // SAFETY: The host keeps the classification rows readable for this call.
    let rows = unsafe {
        records(
            input,
            count,
            stride,
            size_of::<KrSuggestionClassification>(),
        )
    }?;
    let mut previous = None;
    rows.map(|row| {
        let row = row?;
        let offset = field!(row, KrSuggestionClassification, offset)?;
        if previous.map_or(offset != 0, |old| offset <= old) {
            return None;
        }
        address_text_length(
            text.as_bytes(),
            Some(AddressSelection {
                start: offset,
                end: offset,
                composing: false,
            }),
        )?;
        previous = Some(offset);
        Some(SuggestionClassification {
            offset,
            style: Flags::from_bits(field!(row, KrSuggestionClassification, style)?),
        })
    })
    .collect()
}

unsafe extern "C" fn focus_native(handle: *mut c_void, input: *const KrNativeFocus) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the target record during this call.
        let Some(target) = (unsafe { Record::new(input) }).and_then(|row| read_target(&row)) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            let snapshot = shell.snapshot();
            if !snapshot.has_focus_target(target) {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            let surface = snapshot.surface_for_focus_target(target);
            drop(snapshot);
            shell.focus_native_surface(surface);
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let has_target = shell.store.borrow().has_focus_target(target);
            if !has_target {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            // Native view focus routing requires embed-shell chrome surfaces.
            KrResult_KR_ERR_UNSUPPORTED
        }
    })
}

fn read_target(row: &Record<'_, KrNativeFocus>) -> Option<AnchorTarget> {
    let id = field!(row, KrNativeFocus, id)?;
    match field!(row, KrNativeFocus, kind)? {
        0 => variant(
            u32::try_from(id.checked_sub(1)?).ok()?,
            &[
                Element::Address,
                Element::SecurityChip,
                Element::Back,
                Element::Forward,
                Element::Reload,
                Element::NewTab,
                Element::AppMenu,
                Element::Sidebar,
                Element::Toolbar,
                Element::SidebarToggle,
                Element::Library,
                Element::Create,
                Element::Workspace,
                Element::CompactMode,
            ],
        )
        .map(AnchorTarget::Element),
        1 => ActionId::from_raw(id).map(AnchorTarget::Action),
        2 => TabId::from_raw(id).map(AnchorTarget::Tab),
        _ => None,
    }
}

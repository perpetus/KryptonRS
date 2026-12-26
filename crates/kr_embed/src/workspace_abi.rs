//! Workspace catalog and theme publications.

#![expect(unsafe_code, reason = "reads size-checked workspace ABI payloads")]

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

use kr_abi_types::{
    KR_DEFAULT_SPACE, KR_PROFILE_CURRENT, KR_SPACE_PROFILE_IN_USE, KrProfileChoice, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrShellUI, KrSpace,
    KrSpaceProfile, KrWorkspaceTheme,
};
#[cfg(feature = "embed-shell")]
use kr_abi_types::{KrResult_KR_OK, KrStr, KrTabId};
#[cfg(feature = "embed-shell")]
use kr_core::core::ids::TabId;
#[cfg(feature = "embed-shell")]
use kr_core::state::store::Changes;
use kr_core::{
    core::{
        color::Color,
        geometry::Point,
        ids::{ProfileId, SpaceId},
    },
    model::{
        space::{DEFAULT_SPACE, ProfileChoice, Space, SpaceProfile, SpaceProfileStatus},
        workspace_theme::{ThemeColorMode, ThemeHarmony, ThemePoint, ThemeScheme, WorkspaceTheme},
    },
};

use crate::{
    abi_input::{Record, field, owned, records, status, variant},
    spike::{with_result, with_shell},
};

const _: () = assert!(DEFAULT_SPACE == 1 && KR_DEFAULT_SPACE == 1);

pub(super) fn install(table: &mut KrShellUI) {
    table.set_spaces = Some(set_spaces);
    table.set_space_profiles = Some(set_space_profiles);
    table.set_workspace_theme = Some(set_workspace_theme);
    table.show_theme_editor = Some(show_theme_editor);
    table.show_workspace_editor = Some(show_workspace_editor);
    #[cfg(feature = "embed-shell")]
    {
        table.show_tab_icon_editor = Some(show_tab_icon_editor);
    }
    table.space_draft_ready = Some(space_draft_ready);
}

unsafe extern "C" fn set_spaces(
    handle: *mut c_void,
    input: *const KrSpace,
    count: usize,
    stride: usize,
    active: u64,
) {
    with_shell(handle, (), |shell| {
        let minimum = offset_of!(KrSpace, color) + size_of::<u32>();
        // SAFETY: Workspace records and their strings belong to the calling host.
        let Some(rows) = (unsafe { records(input, count, stride, minimum) }) else {
            return;
        };
        let spaces = rows
            .map(|row| {
                let row = row?;
                Some(Space {
                    id: SpaceId::from_raw(field!(row, KrSpace, id)?),
                    // SAFETY: The host keeps the name readable through the callback.
                    name: unsafe { owned(field!(row, KrSpace, name)?) }?,
                    // SAFETY: The host keeps the glyph readable through the callback.
                    glyph: unsafe { owned(field!(row, KrSpace, glyph)?) }?,
                    color: Color(field!(row, KrSpace, color)?),
                })
            })
            .collect::<Option<Vec<_>>>();
        if let Some(spaces) = spaces {
            let active_space = SpaceId::from_raw(active);
            #[cfg(feature = "embed-shell")]
            {
                shell.snapshot_mut().record_spaces(&spaces, active_space);
                shell.mutate_session_changes(move |store| store.set_spaces(spaces, active_space));
            }
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().set_spaces(spaces, active_space);
            }
        }
    });
}

unsafe extern "C" fn set_workspace_theme(
    handle: *mut c_void,
    input: *const KrWorkspaceTheme,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The browser supplies the readable prefix for this payload.
        let Some(value) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(space), Some(theme)) =
            (field!(value, KrWorkspaceTheme, space), read_theme(&value))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let space = SpaceId::from_raw(space);
        #[cfg(feature = "embed-shell")]
        {
            let deferred_theme = theme.clone();
            if let Some(result) = shell.try_mutate_session(move |store, _| {
                match store.set_workspace_theme(space, theme) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            if !shell.snapshot().has_editor_space(space, false) {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_workspace_theme(space, deferred_theme)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().set_workspace_theme(space, theme))
    })
}

fn read_theme(record: &Record<'_, KrWorkspaceTheme>) -> Option<WorkspaceTheme> {
    let scheme = match field!(record, KrWorkspaceTheme, scheme)? {
        0 => ThemeScheme::System,
        1 => ThemeScheme::Light,
        2 => ThemeScheme::Dark,
        _ => return None,
    };
    let harmony = match field!(record, KrWorkspaceTheme, harmony)? {
        0 => ThemeHarmony::Floating,
        1 => ThemeHarmony::Complementary,
        2 => ThemeHarmony::SingleAnalogous,
        3 => ThemeHarmony::SplitComplementary,
        4 => ThemeHarmony::Analogous,
        5 => ThemeHarmony::Triadic,
        _ => return None,
    };
    let mode = match field!(record, KrWorkspaceTheme, mode)? {
        0 => ThemeColorMode::Position,
        1 => ThemeColorMode::Lightness,
        2 => ThemeColorMode::Grayscale,
        _ => return None,
    };
    Some(WorkspaceTheme {
        customized: field!(record, KrWorkspaceTheme, flags)? & 1 != 0,
        scheme,
        harmony,
        mode,
        point_count: usize::try_from(field!(record, KrWorkspaceTheme, point_count)?).ok()?,
        opacity: field!(record, KrWorkspaceTheme, opacity)?,
        texture: field!(record, KrWorkspaceTheme, texture)?,
        lightness: field!(record, KrWorkspaceTheme, lightness)?,
        points: field!(record, KrWorkspaceTheme, points)?.map(|point| ThemePoint {
            position: Point {
                x: point.x,
                y: point.y,
            },
            color: Color(point.color),
        }),
    })
}

extern "C" fn show_theme_editor(handle: *mut c_void, space: u64) -> KrResult {
    let space = SpaceId::from_raw(space);
    #[cfg(feature = "embed-shell")]
    {
        with_result(handle, |shell| {
            if !shell.host.can_edit_workspace_theme() {
                return KrResult_KR_ERR_UNSUPPORTED;
            }
            if !shell.snapshot().has_editor_space(space, true) {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.defer_session(move |session, cx| {
                drop(session.show_theme_editor(space, cx));
            });
            KrResult_KR_OK
        })
    }
    #[cfg(not(feature = "embed-shell"))]
    {
        show_editor(handle, space, true)
    }
}

extern "C" fn show_workspace_editor(handle: *mut c_void, space: u64) -> KrResult {
    let space = SpaceId::from_raw(space);
    #[cfg(feature = "embed-shell")]
    {
        with_result(handle, |shell| {
            if !shell.host.can_edit_workspaces() {
                return KrResult_KR_ERR_UNSUPPORTED;
            }
            if !shell.snapshot().has_editor_space(space, false) {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.defer_session(move |session, cx| session.show_workspace_editor(space, cx));
            KrResult_KR_OK
        })
    }
    #[cfg(not(feature = "embed-shell"))]
    {
        show_editor(handle, space, false)
    }
}

/// The longest icon the contract accepts, in UTF-8 bytes.
#[cfg(feature = "embed-shell")]
const MAX_ICON_BYTES: usize = 128;

/// Opens the icon picker for one tab (`abi_bridge.cpp:996`).
#[cfg(feature = "embed-shell")]
unsafe extern "C" fn show_tab_icon_editor(
    handle: *mut c_void,
    tab: KrTabId,
    glyph: KrStr,
) -> KrResult {
    with_result(handle, |shell| {
        if glyph.size > MAX_ICON_BYTES {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        // SAFETY: The caller owns the string for this call.
        let Some(glyph) = (unsafe { owned(glyph) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(tab) = TabId::from_raw(tab).filter(|tab| shell.snapshot().has_tab(*tab)) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if !shell.host.can_set_tab_icon() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        shell.defer_session(move |session, cx| session.show_tab_icon_editor(tab, &glyph, cx));
        KrResult_KR_OK
    })
}

#[cfg(not(feature = "embed-shell"))]
fn show_editor(handle: *mut c_void, space: Option<SpaceId>, use_active: bool) -> KrResult {
    with_result(handle, |shell| {
        let store = shell.store.borrow();
        let workspaces = store.workspaces();
        let space = if use_active {
            space.or_else(|| workspaces.active())
        } else {
            space
        };
        if space.is_some_and(|id| workspaces.find(id).is_none()) {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        // The embed spike has no editor root to mount.
        KrResult_KR_ERR_UNSUPPORTED
    })
}

extern "C" fn space_draft_ready(
    handle: *mut c_void,
    request: u64,
    space: u64,
    result: KrResult,
) -> KrResult {
    #[cfg(feature = "embed-shell")]
    {
        with_result(handle, |shell| {
            let Some(request) = std::num::NonZeroU64::new(request) else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            let space = SpaceId::from_raw(space);
            if result == KrResult_KR_OK && space.is_none() {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            }
            shell.defer_session(move |session, cx| {
                session.space_draft_ready(request, space, result == KrResult_KR_OK, cx);
            });
            KrResult_KR_OK
        })
    }
    #[cfg(not(feature = "embed-shell"))]
    {
        let _ = (handle, request, space, result);
        KrResult_KR_ERR_UNSUPPORTED
    }
}

unsafe extern "C" fn set_space_profiles(
    handle: *mut c_void,
    choices_ptr: *const KrProfileChoice,
    choice_count: usize,
    choice_size: usize,
    spaces_ptr: *const KrSpaceProfile,
    space_count: usize,
    space_size: usize,
) {
    with_shell(handle, (), |shell| {
        let min_choice = offset_of!(KrProfileChoice, flags) + size_of::<u32>();
        let min_space = offset_of!(KrSpaceProfile, flags) + size_of::<u32>();
        // SAFETY: Host keeps both descriptor arrays readable for the duration of this call.
        let Some(choice_rows) =
            (unsafe { records(choices_ptr, choice_count, choice_size, min_choice) })
        else {
            return;
        };
        // SAFETY: Host keeps both descriptor arrays readable for the duration of this call.
        let Some(space_rows) = (unsafe { records(spaces_ptr, space_count, space_size, min_space) })
        else {
            return;
        };
        let Some(choices) = choice_rows
            .map(|row| {
                let row = row?;
                let id = ProfileId::from_raw(field!(row, KrProfileChoice, id)?)?;
                // SAFETY: Host keeps the name bytes live throughout this callback.
                let name = unsafe { owned(field!(row, KrProfileChoice, name)?) }?;
                let flags = field!(row, KrProfileChoice, flags)?;
                Some(ProfileChoice {
                    id,
                    name,
                    current: (flags & KR_PROFILE_CURRENT as u32) != 0,
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let Some(profiles) = space_rows
            .map(|row| {
                let row = row?;
                let space = SpaceId::from_raw(field!(row, KrSpaceProfile, space)?)?;
                let profile = ProfileId::from_raw(field!(row, KrSpaceProfile, profile)?);
                let status = variant(
                    field!(row, KrSpaceProfile, state)?,
                    &[
                        SpaceProfileStatus::Ready,
                        SpaceProfileStatus::Missing,
                        SpaceProfileStatus::Unavailable,
                    ],
                )?;
                let flags = field!(row, KrSpaceProfile, flags)?;
                Some(SpaceProfile {
                    space,
                    profile,
                    status,
                    in_use: (flags & KR_SPACE_PROFILE_IN_USE as u32) != 0,
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        #[cfg(feature = "embed-shell")]
        shell.mutate_session_changes(move |store| store.set_space_profiles(choices, profiles));
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell
                .store
                .borrow_mut()
                .set_space_profiles(choices, profiles);
        }
    });
}

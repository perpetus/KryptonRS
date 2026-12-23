//! Workspace editor callbacks and draft lifetime at the host boundary.

use std::{ffi::c_void, mem::size_of, num::NonZeroU64};

use gpui::App;
use kr_abi_types::{KrBrowser, KrResult, KrResult_KR_OK, KrSpace, KrStr};
use kr_core::{
    core::{
        ids::{ProfileId, SpaceId, TabId},
        result::{Error, ErrorCode, Result},
    },
    model::{space::Space, workspace_editor::WorkspaceEditKind},
};

use super::{BrowserCallbacks, Record, borrow_str, field, host_call};

type Edit = unsafe extern "C" fn(*mut c_void, u32, *const KrSpace);
type Begin = unsafe extern "C" fn(*mut c_void, u64, *const KrSpace) -> KrResult;
type Finish = unsafe extern "C" fn(*mut c_void, u64, bool) -> KrResult;
type Create = unsafe extern "C" fn(*mut c_void, *const KrSpace, u64, KrStr) -> KrResult;
type SetProfile = unsafe extern "C" fn(*mut c_void, u64, u64, KrStr) -> KrResult;
type SetTabIcon = unsafe extern "C" fn(*mut c_void, u64, KrStr);
type RequestDefault = unsafe extern "C" fn(*mut c_void, u64) -> KrResult;

pub(super) struct WorkspaceCalls {
    edit: Option<Edit>,
    begin: Option<Begin>,
    finish: Option<Finish>,
    create: Option<Create>,
    set_profile: Option<SetProfile>,
    set_tab_icon: Option<SetTabIcon>,
    request_default: Option<RequestDefault>,
    set_default: Option<SetProfile>,
}

impl WorkspaceCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            edit: field!(record, KrBrowser, edit_workspace).flatten(),
            begin: field!(record, KrBrowser, begin_space_draft).flatten(),
            finish: field!(record, KrBrowser, finish_space_draft).flatten(),
            create: field!(record, KrBrowser, create_space).flatten(),
            set_profile: field!(record, KrBrowser, set_space_profile).flatten(),
            set_tab_icon: field!(record, KrBrowser, set_tab_icon).flatten(),
            request_default: field!(record, KrBrowser, request_space_default_container).flatten(),
            set_default: field!(record, KrBrowser, set_space_default_container).flatten(),
        }
    }
}

fn payload(space: &Space) -> KrSpace {
    KrSpace {
        struct_size: size_of::<KrSpace>(),
        id: space.id.map_or(0, SpaceId::get),
        name: borrow_str(&space.name),
        glyph: borrow_str(&space.glyph),
        color: space.color.0,
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_edit_workspaces(&self) -> bool {
        self.editors.workspace.edit.is_some()
    }

    pub(crate) const fn can_draft_space(&self) -> bool {
        self.editors.workspace.begin.is_some() && self.editors.workspace.finish.is_some()
    }

    pub(crate) const fn can_set_space_profiles(&self) -> bool {
        self.editors.workspace.create.is_some() && self.editors.workspace.set_profile.is_some()
    }

    pub(crate) const fn can_set_tab_icon(&self) -> bool {
        self.editors.workspace.set_tab_icon.is_some()
    }

    pub(crate) fn edit_workspace(&self, kind: WorkspaceEditKind, value: &Space, cx: &mut App) {
        if let Some(callback) = self.editors.workspace.edit {
            let value = payload(value);
            host_call(cx, || {
                // SAFETY: Validated slot and borrowed payload are live through the call.
                unsafe { callback(self.context, kind as u32, &raw const value) }
            });
        }
    }

    pub(crate) fn begin_space_draft(
        &self,
        request: NonZeroU64,
        seed: &Space,
        cx: &mut App,
    ) -> bool {
        self.editors.workspace.begin.is_some_and(|callback| {
            let seed = payload(seed);
            host_call(cx, || {
                // SAFETY: Validated slot and borrowed seed are live through the call.
                unsafe { callback(self.context, request.get(), &raw const seed) }
            }) == KrResult_KR_OK
        })
    }

    pub(crate) fn finish_space_draft(&self, space: SpaceId, commit: bool, cx: &mut App) -> bool {
        self.editors.workspace.finish.is_some_and(|callback| {
            host_call(cx, || {
                // SAFETY: The slot and its context came from the live browser's table.
                unsafe { callback(self.context, space.get(), commit) }
            }) == KrResult_KR_OK
        })
    }

    pub(crate) fn create_space(
        &self,
        value: &Space,
        profile: Option<ProfileId>,
        name: &str,
        cx: &mut App,
    ) {
        if let Some(callback) = self.editors.workspace.create {
            let value = payload(value);
            let _ = host_call(cx, || {
                // SAFETY: Validated slot and borrowed strings are live through the call.
                unsafe {
                    callback(
                        self.context,
                        &raw const value,
                        profile.map_or(0, ProfileId::get),
                        borrow_str(name),
                    )
                }
            });
        }
    }

    pub(crate) fn set_space_profile(
        &self,
        space: SpaceId,
        profile: Option<ProfileId>,
        name: &str,
        cx: &mut App,
    ) {
        if let Some(callback) = self.editors.workspace.set_profile {
            let _ = host_call(cx, || {
                // SAFETY: Validated slot and borrowed name are live through the call.
                unsafe {
                    callback(
                        self.context,
                        space.get(),
                        profile.map_or(0, ProfileId::get),
                        borrow_str(name),
                    )
                }
            });
        }
    }

    pub(crate) fn set_tab_icon(&self, tab: TabId, glyph: &str, cx: &mut App) {
        if let Some(callback) = self.editors.workspace.set_tab_icon {
            host_call(cx, || {
                // SAFETY: The validated icon callback borrows the glyph only for the call.
                unsafe { callback(self.context, tab.get(), borrow_str(glyph)) }
            });
        }
    }

    pub(crate) fn request_default_container(&self, space: SpaceId, cx: &mut App) {
        if let Some(callback) = self.editors.workspace.request_default {
            let _ = host_call(cx, || {
                // SAFETY: The slot and context belong to the live browser.
                unsafe { callback(self.context, space.get()) }
            });
        }
    }

    pub(crate) fn set_default_container(
        &self,
        space: SpaceId,
        profile: ProfileId,
        id: &str,
        cx: &mut App,
    ) -> Result {
        let Some(callback) = self.editors.workspace.set_default else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Default container editing unavailable",
            ));
        };
        let result = host_call(cx, || {
            // SAFETY: The validated callback borrows the container id until it returns.
            unsafe { callback(self.context, space.get(), profile.get(), borrow_str(id)) }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else {
            Err(Error::new(
                ErrorCode::Platform,
                "Default container edit failed",
            ))
        }
    }
}

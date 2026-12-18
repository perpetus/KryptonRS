//! Outbound `KrBrowser` container catalog callbacks (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for container catalog management"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrContainerEdit, KrContainerEditKind_KR_CONTAINER_CREATE,
    KrContainerEditKind_KR_CONTAINER_MOVE, KrContainerEditKind_KR_CONTAINER_REMOVE,
    KrContainerEditKind_KR_CONTAINER_UPDATE, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK,
};
use kr_core::{
    core::{
        ids::ProfileId,
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::containers::{Container, ContainerEdit},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str};

type RequestContainers = unsafe extern "C" fn(*mut c_void, u64) -> KrResult;
type EditContainer = unsafe extern "C" fn(*mut c_void, *const KrContainerEdit) -> KrResult;

pub(super) struct ContainerCalls {
    request_containers: Option<RequestContainers>,
    edit_container: Option<EditContainer>,
}

impl ContainerCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            request_containers: field!(record, KrBrowser, request_containers).flatten(),
            edit_container: field!(record, KrBrowser, edit_container).flatten(),
        }
    }
}

fn edit_kind_to_abi(kind: ContainerEdit) -> u32 {
    let raw = match kind {
        ContainerEdit::Create => KrContainerEditKind_KR_CONTAINER_CREATE,
        ContainerEdit::Update => KrContainerEditKind_KR_CONTAINER_UPDATE,
        ContainerEdit::Remove => KrContainerEditKind_KR_CONTAINER_REMOVE,
        ContainerEdit::Move => KrContainerEditKind_KR_CONTAINER_MOVE,
    };
    u32::try_from(raw).unwrap_or(0)
}

impl BrowserCallbacks {
    pub(crate) fn can_edit_containers(&self) -> bool {
        self.containers.request_containers.is_some() && self.containers.edit_container.is_some()
    }

    pub(crate) fn request_containers(&self, cx: &mut App, profile: ProfileId) -> CoreResult {
        let Some(callback) = self.containers.request_containers else {
            return Err(Error::new(ErrorCode::Unsupported, "Containers unavailable"));
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, profile.get()) }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else if result == KrResult_KR_ERR_UNSUPPORTED {
            Err(Error::new(ErrorCode::Unsupported, "Containers unavailable"))
        } else {
            Err(Error::new(ErrorCode::Platform, "Container request failed"))
        }
    }

    pub(crate) fn edit_container(
        &self,
        cx: &mut App,
        profile: ProfileId,
        kind: ContainerEdit,
        container: &Container,
        index: usize,
    ) -> CoreResult {
        let Some(callback) = self.containers.edit_container else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Container editing unavailable",
            ));
        };
        let raw = KrContainerEdit {
            struct_size: size_of::<KrContainerEdit>(),
            profile: profile.get(),
            kind: edit_kind_to_abi(kind),
            id: borrow_str(&container.id),
            name: borrow_str(&container.name),
            icon: container.icon as u32,
            color: container.color.0,
            index,
        };
        let result = host_call(cx, || {
            // SAFETY: Host context and stack `raw` remain live for the synchronous call.
            unsafe { callback(self.context, &raw const raw) }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else if result == KrResult_KR_ERR_UNSUPPORTED {
            Err(Error::new(
                ErrorCode::Unsupported,
                "Container editing unavailable",
            ))
        } else {
            Err(Error::new(
                ErrorCode::InvalidArgument,
                "Container edit rejected",
            ))
        }
    }
}

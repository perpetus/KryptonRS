//! Outbound `KrBrowser` local-model callbacks (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callback for local model management"
)]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{KrBrowser, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK};
use kr_core::{
    core::result::{Error, ErrorCode, Result as CoreResult},
    model::local_models::{LocalModelCommand, LocalModelKind},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type ManageLocalModel = unsafe extern "C" fn(*mut c_void, u32, u32, u32) -> KrResult;

pub(super) struct LocalModelCalls {
    manage_local_model: Option<ManageLocalModel>,
}

impl LocalModelCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            manage_local_model: field!(record, KrBrowser, manage_local_model).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) fn can_manage_local_models(&self) -> bool {
        self.local_models.manage_local_model.is_some()
    }

    pub(crate) fn manage_local_model(
        &self,
        cx: &mut App,
        kind: LocalModelKind,
        id: u32,
        command: LocalModelCommand,
    ) -> CoreResult {
        let Some(callback) = self.local_models.manage_local_model else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Local models unavailable",
            ));
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, kind as u32, id, command as u32) }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else if result == KrResult_KR_ERR_UNSUPPORTED {
            Err(Error::new(
                ErrorCode::Unsupported,
                "Local models unavailable",
            ))
        } else {
            Err(Error::new(
                ErrorCode::Platform,
                "Local model command rejected",
            ))
        }
    }
}

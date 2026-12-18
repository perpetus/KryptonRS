//! Outbound `KrBrowser` optional privacy-feature callbacks (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for optional privacy features"
)]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{KrBrowser, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK};
use kr_core::core::{
    ids::PrivacyFeatureId,
    result::{Error, ErrorCode, Result as CoreResult},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type VisibilityChanged = unsafe extern "C" fn(*mut c_void, bool);
type SetFeature = unsafe extern "C" fn(*mut c_void, u64, bool) -> KrResult;
type Relaunch = unsafe extern "C" fn(*mut c_void);

pub(super) struct PrivacyCalls {
    visibility_changed: Option<VisibilityChanged>,
    set_feature: Option<SetFeature>,
    relaunch: Option<Relaunch>,
}

impl PrivacyCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            visibility_changed: field!(record, KrBrowser, privacy_features_visibility_changed)
                .flatten(),
            set_feature: field!(record, KrBrowser, set_privacy_feature).flatten(),
            relaunch: field!(record, KrBrowser, relaunch_browser).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) fn can_edit_privacy_features(&self) -> bool {
        self.privacy.visibility_changed.is_some() && self.privacy.set_feature.is_some()
    }

    pub(crate) fn can_relaunch_browser(&self) -> bool {
        self.privacy.relaunch.is_some()
    }

    pub(crate) fn privacy_features_visibility_changed(&self, cx: &mut App, visible: bool) {
        if let Some(callback) = self.privacy.visibility_changed {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, visible) };
            });
        }
    }

    pub(crate) fn set_privacy_feature(
        &self,
        cx: &mut App,
        id: PrivacyFeatureId,
        enabled: bool,
    ) -> CoreResult {
        if !self.can_edit_privacy_features() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Optional features unavailable",
            ));
        }
        let Some(callback) = self.privacy.set_feature else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Optional features unavailable",
            ));
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, id.get(), enabled) }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else if result == KrResult_KR_ERR_UNSUPPORTED {
            Err(Error::new(
                ErrorCode::Unsupported,
                "Optional feature change unsupported",
            ))
        } else {
            Err(Error::new(
                ErrorCode::Platform,
                "Optional feature change rejected",
            ))
        }
    }

    pub(crate) fn relaunch_browser(&self, cx: &mut App) {
        if let Some(callback) = self.privacy.relaunch {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context) };
            });
        }
    }
}

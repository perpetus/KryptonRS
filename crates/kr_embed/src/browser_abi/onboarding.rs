//! Outbound first-run setup calls.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for first-run setup"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{KrBrowser, KrOnboardingResult, KrResult};
use kr_core::{
    core::{
        flags::Flags,
        ids::{ImportSourceId, SearchEngineId},
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::onboarding::{ImportData, OnboardingOutcome, OnboardingStep},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::{host_call, host_call_without_app},
};

use super::{BrowserCallbacks, map_kr_result};

type VisibilityChanged = unsafe extern "C" fn(*mut c_void, bool);
type StartImport = unsafe extern "C" fn(*mut c_void, u64, u32) -> KrResult;
type Finished = unsafe extern "C" fn(*mut c_void, *const KrOnboardingResult);

pub(super) struct OnboardingCalls {
    visibility_changed: Option<VisibilityChanged>,
    start_import: Option<StartImport>,
    finished: Option<Finished>,
}

impl OnboardingCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            visibility_changed: field!(record, KrBrowser, onboarding_visibility_changed).flatten(),
            start_import: field!(record, KrBrowser, start_import).flatten(),
            finished: field!(record, KrBrowser, onboarding_finished).flatten(),
        }
    }
}

const fn result(outcome: OnboardingOutcome, last_step: OnboardingStep) -> KrOnboardingResult {
    KrOnboardingResult {
        struct_size: size_of::<KrOnboardingResult>(),
        outcome: outcome as u32,
        last_step: last_step as u32,
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_onboard(&self) -> bool {
        self.onboarding.finished.is_some()
    }

    pub(crate) const fn can_import(&self) -> bool {
        self.onboarding.start_import.is_some()
    }

    pub(crate) fn onboarding_visibility_changed(&self, cx: &mut App, visible: bool) {
        if let Some(callback) = self.onboarding.visibility_changed {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, visible) };
            });
        }
    }

    pub(crate) fn start_import(
        &self,
        cx: &mut App,
        source: ImportSourceId,
        items: Flags<ImportData>,
    ) -> CoreResult {
        let callback = self
            .onboarding
            .start_import
            .ok_or_else(|| Error::new(ErrorCode::Unsupported, "import unavailable"))?;
        map_kr_result(
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, source.get(), items.bits()) }
            }),
            "import unavailable",
            "import rejected",
        )
    }

    pub(crate) fn ask_default_browser(&self, cx: &mut App) -> CoreResult {
        map_kr_result(
            self.settings_calls
                .request_default_browser(self.context, cx),
            "default browser unavailable",
            "default browser request rejected",
        )
    }

    pub(crate) fn choose_search_engine(&self, cx: &mut App, engine: SearchEngineId) -> CoreResult {
        map_kr_result(
            self.settings_calls
                .set_default_search_engine(self.context, engine.get(), cx),
            "search choice unavailable",
            "search engine rejected",
        )
    }

    pub(crate) fn onboarding_finished(
        &self,
        cx: &mut App,
        outcome: OnboardingOutcome,
        last_step: OnboardingStep,
    ) {
        if let Some(callback) = self.onboarding.finished {
            let value = result(outcome, last_step);
            host_call(cx, || {
                // SAFETY: The host context is live, and reads the record during the call.
                unsafe { callback(self.context, &raw const value) };
            });
        }
    }

    /// Reports a flow that ends with its window, unless its outcome is known.
    pub(crate) fn onboarding_interrupted(&self, unreported: Option<OnboardingStep>) {
        if let Some((callback, step)) = self.onboarding.finished.zip(unreported) {
            let value = result(OnboardingOutcome::Closed, step);
            host_call_without_app(|| {
                // SAFETY: The host destroys the shell with its context still live.
                unsafe { callback(self.context, &raw const value) };
            });
        }
        if let Some(callback) = self.onboarding.visibility_changed {
            host_call_without_app(|| {
                // SAFETY: The host destroys the shell with its context still live.
                unsafe { callback(self.context, false) };
            });
        }
    }
}

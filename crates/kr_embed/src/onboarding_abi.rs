//! The browser's request to show first-run setup.

#![expect(unsafe_code, reason = "reads one size-prefixed record")]

use std::ffi::c_void;

use kr_abi_types::{
    KrOnboardingFlags_KR_ONBOARDING_FIRST_RUN, KrOnboardingRequest, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellUI,
};
use kr_core::model::onboarding::{ONBOARDING_STEP_COUNT, OnboardingStep};

use crate::{
    abi_input::{Record, field, variant},
    shell::with_result,
};

/// Steps in ABI order.
const STEPS: [OnboardingStep; ONBOARDING_STEP_COUNT] = [
    OnboardingStep::Ignition,
    OnboardingStep::Shape,
    OnboardingStep::Color,
    OnboardingStep::Import,
    OnboardingStep::Search,
    OnboardingStep::Privacy,
    OnboardingStep::DefaultBrowser,
    OnboardingStep::Ready,
    OnboardingStep::Sync,
];

pub(super) fn install(ui: &mut KrShellUI) {
    ui.show_onboarding = Some(show);
}

unsafe extern "C" fn show(handle: *mut c_void, request: *const KrOnboardingRequest) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let Some((flags, step)) = (unsafe { Record::new(request) }).and_then(|record| {
            Some((
                field!(record, KrOnboardingRequest, flags)?,
                variant(field!(record, KrOnboardingRequest, step)?, &STEPS)?,
            ))
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if !shell.host.can_onboard() {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        let first_run = flags & KrOnboardingFlags_KR_ONBOARDING_FIRST_RUN.cast_unsigned() != 0;
        shell.defer_session(move |session, cx| {
            if let Err(error) = session.show_onboarding(first_run, step, cx) {
                log::warn!("onboarding: it can't open: {error}");
            }
        });
        KrResult_KR_OK
    })
}

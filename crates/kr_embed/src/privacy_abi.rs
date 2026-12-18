//! Incremental publication of the privacy choices shared by onboarding and Settings.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed privacy records and their ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrPrivacyFeature, KrPrivacyFeatureId, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI,
};
use kr_core::{
    core::{flags::Flags, ids::PrivacyFeatureId},
    model::privacy_features::{PrivacyFeature, PrivacyFeatureGroup, PrivacyRisk},
};

use crate::{
    abi_input::{Record, field, owned},
    catalog_abi::publish,
    spike::with_result,
};

pub(super) fn install(ui: &mut KrShellUI) {
    ui.upsert_privacy_feature = Some(upsert);
    ui.remove_privacy_feature = Some(remove);
}

unsafe extern "C" fn upsert(handle: *mut c_void, input: *const KrPrivacyFeature) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(feature) = (unsafe { read_feature(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.upsert_privacy_feature(feature))
    })
}

extern "C" fn remove(handle: *mut c_void, id: KrPrivacyFeatureId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = PrivacyFeatureId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.remove_privacy_feature(id))
    })
}

unsafe fn read_feature(input: *const KrPrivacyFeature) -> Option<PrivacyFeature> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    // SAFETY: The host keeps the title readable for this call.
    let title = unsafe { owned(field!(row, KrPrivacyFeature, title)?) }?;
    if title.is_empty() {
        return None;
    }
    Some(PrivacyFeature {
        id: PrivacyFeatureId::from_raw(field!(row, KrPrivacyFeature, id)?)?,
        group: match field!(row, KrPrivacyFeature, group)? {
            0 => PrivacyFeatureGroup::Remote,
            1 => PrivacyFeatureGroup::LocalNetwork,
            2 => PrivacyFeatureGroup::OnDevice,
            _ => return None,
        },
        risk: match field!(row, KrPrivacyFeature, risk)? {
            0 => PrivacyRisk::None,
            1 => PrivacyRisk::Low,
            2 => PrivacyRisk::Moderate,
            3 => PrivacyRisk::High,
            _ => return None,
        },
        flags: Flags::from_bits(field!(row, KrPrivacyFeature, flags)?),
        order: field!(row, KrPrivacyFeature, order)?,
        title,
        // SAFETY: The host keeps each string readable for conversion.
        summary: unsafe { owned(field!(row, KrPrivacyFeature, summary)?) }?,
        // SAFETY: The host keeps each string readable for conversion.
        data_shared: unsafe { owned(field!(row, KrPrivacyFeature, data_shared)?) }?,
        // SAFETY: The host keeps each string readable for conversion.
        risk_detail: unsafe { owned(field!(row, KrPrivacyFeature, risk_detail)?) }?,
        // SAFETY: The host keeps each string readable for conversion.
        when_off: unsafe { owned(field!(row, KrPrivacyFeature, when_off)?) }?,
        // SAFETY: The host keeps each string readable for conversion.
        manage_url: unsafe { owned(field!(row, KrPrivacyFeature, manage_url)?) }?,
    })
}

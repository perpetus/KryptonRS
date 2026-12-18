//! Optional privacy features in processing-location and browser-defined order.

use crate::model::{
    privacy_features::{PrivacyFeature, PrivacyFeatureFlag, PrivacyFeatureGroup, PrivacyRisk},
    ui_text::privacy::PrivacyText,
};
use crate::state::privacy_features::PrivacyFeaturesState;

/// Caption for a processing-location group.
#[must_use]
pub const fn privacy_group_text(group: PrivacyFeatureGroup) -> PrivacyText {
    match group {
        PrivacyFeatureGroup::Remote => PrivacyText::PrivacyRemote,
        PrivacyFeatureGroup::LocalNetwork => PrivacyText::PrivacyLocalNetwork,
        PrivacyFeatureGroup::OnDevice => PrivacyText::PrivacyOnDevice,
    }
}

/// Caption for the browser's risk classification.
#[must_use]
pub const fn privacy_risk_text(risk: PrivacyRisk) -> PrivacyText {
    match risk {
        PrivacyRisk::None => PrivacyText::PrivacyRiskNone,
        PrivacyRisk::Low => PrivacyText::PrivacyRiskLow,
        PrivacyRisk::Moderate => PrivacyText::PrivacyRiskModerate,
        PrivacyRisk::High => PrivacyText::PrivacyRiskHigh,
    }
}

/// Browser-owned feature data and its local edit state.
#[derive(Clone, Copy, Debug)]
pub struct PrivacyFeatureRow<'a> {
    pub value: &'a PrivacyFeature,
    pub risk_caption: PrivacyText,
    pub editable: bool,
}

/// Reusable row order and the aggregate restart notice.
#[derive(Debug, Default)]
pub struct PrivacyFeatureRows {
    order: Vec<usize>,
    restart_pending: bool,
}

impl PrivacyFeatureRows {
    /// Refresh when the backing privacy feature revision changes.
    #[expect(
        clippy::indexing_slicing,
        reason = "The row indices are built from this exact snapshot before the sort"
    )]
    pub fn rebuild(&mut self, state: &PrivacyFeaturesState) {
        let features = state.features();
        self.restart_pending = features
            .iter()
            .any(|item| item.flags.has(PrivacyFeatureFlag::RestartPending));
        self.order.clear();
        self.order.extend(0..features.len());
        self.order.sort_unstable_by_key(|&index| {
            let item = &features[index];
            (item.group as u32, item.order, item.id)
        });
    }

    /// Retain the browser's confirmation record while the prompt is open.
    #[must_use]
    pub fn present<'a>(&'a self, state: &'a PrivacyFeaturesState) -> PrivacyFeatures<'a> {
        PrivacyFeatures {
            state,
            order: &self.order,
            confirmation: state.confirmation.and_then(|id| state.find(id)),
            restart_pending: self.restart_pending,
        }
    }
}

/// Settings and onboarding use the same feature order and restart status.
#[derive(Debug)]
pub struct PrivacyFeatures<'a> {
    pub state: &'a PrivacyFeaturesState,
    order: &'a [usize],
    pub confirmation: Option<&'a PrivacyFeature>,
    pub restart_pending: bool,
}

impl PrivacyFeatures<'_> {
    /// Present rows against the same authoritative snapshot used to build the order.
    pub fn rows(&self) -> impl Iterator<Item = PrivacyFeatureRow<'_>> {
        self.order
            .iter()
            .filter_map(|&index| self.state.features().get(index))
            .map(|item| PrivacyFeatureRow {
                value: item,
                risk_caption: privacy_risk_text(item.risk),
                editable: self.state.editable_feature(item),
            })
    }
}

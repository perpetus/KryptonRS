use crate::core::{
    flags::{Flag, Flags},
    ids::PrivacyFeatureId,
};

/// Groups a setting by where its data is processed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PrivacyFeatureGroup {
    Remote,
    LocalNetwork,
    #[default]
    OnDevice,
}

/// Browser-supplied risk classification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PrivacyRisk {
    #[default]
    None,
    Low,
    Moderate,
    High,
}

/// Current feature state and availability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PrivacyFeatureFlag {
    Enabled = 1 << 0,
    NeedsRestart = 1 << 1,
    RestartPending = 1 << 2,
    Managed = 1 << 3,
    Onboarding = 1 << 4,
}

impl Flag for PrivacyFeatureFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Browser-owned privacy feature record, including its descriptive data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyFeature {
    pub id: PrivacyFeatureId,
    pub group: PrivacyFeatureGroup,
    pub risk: PrivacyRisk,
    pub flags: Flags<PrivacyFeatureFlag>,
    pub order: u32,
    pub title: String,
    pub summary: String,
    pub data_shared: String,
    pub risk_detail: String,
    pub when_off: String,
    pub manage_url: String,
}

/// Messages for privacy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyText {
    PrivacyOptionalFeatures,
    PrivacyRemote,
    PrivacyLocalNetwork,
    PrivacyOnDevice,
    PrivacyRiskNone,
    PrivacyRiskLow,
    PrivacyRiskModerate,
    PrivacyRiskHigh,
    PrivacyRestart,
    PrivacyRelaunch,
    PrivacyConfirm,
    PrivacyEnable,
    PrivacyCancel,
    PrivacyShared,
    PrivacyRisk,
    PrivacyOff,
    PrivacyDetails,
    PrivacyManage,
    PrivacyError,
}

impl PrivacyText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::PrivacyOptionalFeatures => "privacy-optional-features",
            Self::PrivacyRemote => "privacy-remote",
            Self::PrivacyLocalNetwork => "privacy-local-network",
            Self::PrivacyOnDevice => "privacy-on-device",
            Self::PrivacyRiskNone => "privacy-risk-none",
            Self::PrivacyRiskLow => "privacy-risk-low",
            Self::PrivacyRiskModerate => "privacy-risk-moderate",
            Self::PrivacyRiskHigh => "privacy-risk-high",
            Self::PrivacyRestart => "privacy-restart",
            Self::PrivacyRelaunch => "privacy-relaunch",
            Self::PrivacyConfirm => "privacy-confirm",
            Self::PrivacyEnable => "privacy-enable",
            Self::PrivacyCancel => "privacy-cancel",
            Self::PrivacyShared => "privacy-shared",
            Self::PrivacyRisk => "privacy-risk",
            Self::PrivacyOff => "privacy-off",
            Self::PrivacyDetails => "privacy-details",
            Self::PrivacyManage => "privacy-manage",
            Self::PrivacyError => "privacy-error",
        }
    }
}

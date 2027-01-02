use crate::{
    core::{ids::PrivacyFeatureId, result::Result},
    model::privacy_features::PrivacyFeature,
    state::{
        privacy_features::PrivacyFeaturesState,
        store::{Changes, Dirty, Store},
    },
};

impl Store {
    /// Browser privacy choices used by Settings and onboarding.
    #[must_use]
    pub const fn privacy_features(&self) -> &PrivacyFeaturesState {
        &self.privacy_features
    }

    /// Publishes one choice and acknowledges any pending change to it.
    pub fn upsert_privacy_feature(&mut self, feature: PrivacyFeature) -> Result<Changes> {
        self.privacy_features.upsert(feature)?;
        Ok(Dirty::PrivacyFeatures.into())
    }

    /// Removes one browser privacy choice and its pending change.
    pub fn remove_privacy_feature(&mut self, id: PrivacyFeatureId) -> Result<Changes> {
        self.privacy_features.remove(id)?;
        Ok(Dirty::PrivacyFeatures.into())
    }

    /// Updates Privacy feature surface visibility and capabilities.
    #[must_use]
    pub fn set_privacy_visible(
        &mut self,
        visible: bool,
        editable: bool,
        relaunch: bool,
    ) -> Changes {
        let prev = self.privacy_features.revision;
        self.privacy_features
            .set_visible(visible, editable, relaunch);
        if self.privacy_features.revision == prev {
            Changes::default()
        } else {
            Dirty::PrivacyFeatures.into()
        }
    }

    /// Starts a toggle request for an optional privacy feature.
    /// Returns `(should_send_to_host, changes)`.
    #[must_use]
    pub fn request_privacy_feature(
        &mut self,
        id: PrivacyFeatureId,
        enabled: bool,
    ) -> (bool, Changes) {
        let prev = self.privacy_features.revision;
        // Without the assistant, the browser keeps none of its chats.
        let loses_chats = self.agent.switch == Some(id) && !self.agent.chats().is_empty();
        let send = self.privacy_features.request(id, enabled, loses_chats);
        let changes = if self.privacy_features.revision == prev {
            Changes::default()
        } else {
            Dirty::PrivacyFeatures.into()
        };
        (send, changes)
    }

    /// Confirms the change of an optional privacy feature that asked first.
    /// Returns `(should_send_to_host, changes)`.
    #[must_use]
    pub fn confirm_privacy_feature(&mut self, id: PrivacyFeatureId) -> (bool, Changes) {
        let prev = self.privacy_features.revision;
        let send = self.privacy_features.confirm(id);
        let changes = if self.privacy_features.revision == prev {
            Changes::default()
        } else {
            Dirty::PrivacyFeatures.into()
        };
        (send, changes)
    }

    /// Cancels an active privacy confirmation prompt without mutating host state.
    #[must_use]
    pub fn cancel_privacy_confirmation(&mut self) -> Changes {
        let prev = self.privacy_features.revision;
        self.privacy_features.cancel_confirmation();
        if self.privacy_features.revision == prev {
            Changes::default()
        } else {
            Dirty::PrivacyFeatures.into()
        }
    }

    /// Marks a pending privacy feature change as rejected by the browser.
    #[must_use]
    pub fn reject_privacy_feature(&mut self, id: PrivacyFeatureId) -> Changes {
        self.privacy_features.reject(id);
        Dirty::PrivacyFeatures.into()
    }
}

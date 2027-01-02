use std::collections::HashMap;

use crate::core::{
    ids::PrivacyFeatureId,
    result::{Error, ErrorCode, Result},
};
use crate::model::privacy_features::{PrivacyFeature, PrivacyFeatureFlag, PrivacyRisk};

/// The browser owns the saved choices. An intent stays pending until acknowledged.
#[derive(Debug, Default)]
pub struct PrivacyFeaturesState {
    features: Vec<PrivacyFeature>,
    pending: HashMap<PrivacyFeatureId, bool>,
    /// The feature whose switch waits for an answer from the user.
    pub confirmation: Option<PrivacyFeatureId>,
    pub visible: bool,
    pub can_edit: bool,
    pub can_relaunch: bool,
    pub failed: bool,
    pub revision: u64,
}

impl PrivacyFeaturesState {
    /// Reads the browser-published records in publication order.
    #[must_use]
    pub fn features(&self) -> &[PrivacyFeature] {
        &self.features
    }

    /// Finds the current record for a feature.
    #[must_use]
    pub fn find(&self, id: PrivacyFeatureId) -> Option<&PrivacyFeature> {
        self.features.iter().find(|feature| feature.id == id)
    }

    /// Reads a pending enabled value.
    #[must_use]
    pub fn pending(&self, id: PrivacyFeatureId) -> Option<bool> {
        self.pending.get(&id).copied()
    }

    /// Applies the browser's authoritative choice and resolves any matching intent.
    pub fn upsert(&mut self, value: PrivacyFeature) -> Result {
        if value.title.is_empty() {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid optional feature",
            ));
        }
        let id = value.id;
        let enabled = value.flags.has(PrivacyFeatureFlag::Enabled);
        let mut switched = false;
        if let Some(item) = self.features.iter_mut().find(|feature| feature.id == id) {
            switched = item.flags.has(PrivacyFeatureFlag::Enabled) != enabled;
            *item = value;
        } else {
            self.features.push(value);
        }
        self.pending.remove(&id);
        if self.confirmation == Some(id) && (switched || !self.editable(id)) {
            self.confirmation = None;
        }
        self.failed = false;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Removes a feature and its outstanding work.
    pub fn remove(&mut self, id: PrivacyFeatureId) -> Result {
        let index = self
            .features
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown optional feature"))?;
        self.features.remove(index);
        self.pending.remove(&id);
        if self.confirmation == Some(id) {
            self.confirmation = None;
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Checks whether a change can be started or confirmed.
    #[must_use]
    pub fn editable(&self, id: PrivacyFeatureId) -> bool {
        self.find(id)
            .is_some_and(|item| self.editable_feature(item))
    }

    pub(crate) fn editable_feature(&self, item: &PrivacyFeature) -> bool {
        self.visible
            && self.can_edit
            && !self.pending.contains_key(&item.id)
            && !item.flags.has(PrivacyFeatureFlag::Managed)
    }

    /// Returns true when the caller should send the intent to the browser.
    /// `loses_data` makes the user confirm that the feature goes off.
    #[must_use]
    pub fn request(&mut self, id: PrivacyFeatureId, enabled: bool, loses_data: bool) -> bool {
        if !self.visible
            || !self.can_edit
            || self.confirmation.is_some()
            || self.pending.contains_key(&id)
        {
            return false;
        }
        let Some(item) = self.find(id) else {
            return false;
        };
        if item.flags.has(PrivacyFeatureFlag::Managed)
            || item.flags.has(PrivacyFeatureFlag::Enabled) == enabled
        {
            return false;
        }
        let needs_confirmation = if enabled {
            matches!(item.risk, PrivacyRisk::Moderate | PrivacyRisk::High)
        } else {
            loses_data
        };
        self.failed = false;
        self.revision = self.revision.wrapping_add(1);
        if needs_confirmation {
            self.confirmation = Some(id);
            return false;
        }
        self.pending.insert(id, enabled);
        true
    }

    /// Queues the other state of the switch after the user confirms.
    #[must_use]
    pub fn confirm(&mut self, id: PrivacyFeatureId) -> bool {
        if self.confirmation != Some(id) || !self.editable(id) {
            return false;
        }
        let Some(item) = self.find(id) else {
            return false;
        };
        let enabled = !item.flags.has(PrivacyFeatureFlag::Enabled);
        self.confirmation = None;
        self.pending.insert(id, enabled);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Dismisses the confirmation without changing the browser choice.
    pub fn cancel_confirmation(&mut self) {
        if self.confirmation.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Clears the pending intent after a browser rejection.
    pub fn reject(&mut self, id: PrivacyFeatureId) {
        self.pending.remove(&id);
        self.failed = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Updates surface visibility and capabilities.
    pub fn set_visible(&mut self, visible: bool, editable: bool, relaunch: bool) {
        if (self.visible, self.can_edit, self.can_relaunch) == (visible, editable, relaunch) {
            return;
        }
        self.visible = visible;
        self.can_edit = editable;
        self.can_relaunch = relaunch;
        if !visible {
            self.confirmation = None;
        }
        self.revision = self.revision.wrapping_add(1);
    }
}

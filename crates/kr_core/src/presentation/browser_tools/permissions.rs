//! Site permission filtering and editable choices.

use crate::core::ids::PermissionId;
use crate::model::{
    browser_tools::{PermissionKind, PermissionSetting, SitePermission},
    ui_text::browser_tools::BrowserToolsText,
};
use crate::state::browser_tools::{
    PermissionsState, permission_setting_allowed, tool_search_matches,
};

/// The order of permission options when all are allowed.
pub const PERMISSION_SETTINGS: [PermissionSetting; 5] = [
    PermissionSetting::Default,
    PermissionSetting::Allow,
    PermissionSetting::Block,
    PermissionSetting::Ask,
    PermissionSetting::Session,
];

/// A permission row borrowing the browser's record and carrying its fixed set of choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionRow<'a> {
    pub id: PermissionId,
    pub origin: &'a str,
    pub label: &'a str,
    pub description: &'a str,
    pub kind: PermissionKind,
    pub setting: PermissionSetting,
    pub editable: bool,
    pub managed: bool,
    choices: PermissionChoices,
}

impl PermissionRow<'_> {
    /// The allowed options and the persisted value, in source order.
    #[must_use]
    pub fn choices(&self) -> &[PermissionSetting] {
        self.choices.values.split_at(self.choices.count).0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PermissionChoices {
    values: [PermissionSetting; PERMISSION_SETTINGS.len()],
    count: usize,
}

impl PermissionChoices {
    #[expect(
        clippy::indexing_slicing,
        reason = "Options and row indices are built from the same fixed table or current snapshot"
    )]
    fn from_item(item: &SitePermission) -> Self {
        let mut choices = [PermissionSetting::Default; PERMISSION_SETTINGS.len()];
        let mut count = 0;
        for setting in PERMISSION_SETTINGS
            .into_iter()
            .filter(|&setting| permission_setting_allowed(item, setting))
        {
            choices[count] = setting;
            count += 1;
        }
        // The current setting must stay visible even when it cannot be chosen again.
        if !choices[..count].contains(&item.setting) {
            choices[count] = item.setting;
            count += 1;
        }
        Self {
            values: choices,
            count,
        }
    }
}

#[derive(Debug)]
struct PermissionRowData {
    index: usize,
    editable: bool,
    choices: PermissionChoices,
}

impl PermissionRowData {
    fn item<'a>(&self, state: &'a PermissionsState) -> Option<PermissionRow<'a>> {
        let item = state.entries().get(self.index)?;
        Some(PermissionRow {
            id: item.id,
            origin: &item.origin,
            label: &item.label,
            description: &item.description,
            kind: item.kind,
            setting: item.setting,
            editable: self.editable,
            managed: item.managed,
            choices: self.choices,
        })
    }
}

/// The visible count passed to the Fluent permissions status message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionStatus {
    pub count: usize,
}

impl PermissionStatus {
    /// Message key for the visible permission count.
    #[must_use]
    pub const fn text() -> BrowserToolsText {
        BrowserToolsText::PermissionStatus
    }
}

/// Reusable visible order for a site permissions snapshot.
#[derive(Debug, Default)]
pub struct PermissionRows {
    order: Vec<PermissionRowData>,
}

impl PermissionRows {
    /// Refresh on source or permissions revision changes.
    #[expect(
        clippy::indexing_slicing,
        reason = "Options and row indices are built from the same fixed table or current snapshot"
    )]
    pub fn rebuild(&mut self, state: &PermissionsState) {
        let permissions = state.entries();
        self.order.clear();
        self.order.extend(
            permissions
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    (state.origin.is_empty() || item.origin == state.origin)
                        && (tool_search_matches(&item.label, &state.search)
                            || tool_search_matches(&item.origin, &state.search)
                            || tool_search_matches(&item.description, &state.search))
                })
                .map(|(index, item)| PermissionRowData {
                    index,
                    editable: state.can_edit && !item.managed,
                    choices: PermissionChoices::from_item(item),
                }),
        );
        self.order.sort_unstable_by(|a, b| {
            let (a, b) = (&permissions[a.index], &permissions[b.index]);
            a.origin
                .cmp(&b.origin)
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// The visible count and localized status key.
    #[must_use]
    pub const fn status(&self) -> PermissionStatus {
        PermissionStatus {
            count: self.order.len(),
        }
    }

    /// Reset is available only with a site-specific scope.
    #[must_use]
    pub fn can_reset(state: &PermissionsState) -> bool {
        state.can_reset && !state.origin.is_empty()
    }

    /// Borrow one permission by its visible position.
    #[must_use]
    pub fn row_at<'a>(
        &self,
        state: &'a PermissionsState,
        position: usize,
    ) -> Option<PermissionRow<'a>> {
        self.order.get(position)?.item(state)
    }

    /// Borrow browser fields and return the cached choices.
    pub fn rows<'a>(
        &'a self,
        state: &'a PermissionsState,
    ) -> impl Iterator<Item = PermissionRow<'a>> {
        self.order.iter().filter_map(|row| row.item(state))
    }
}

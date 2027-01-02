//! The settings that the preview's browser offers, so that every Settings page
//! has rows to draw. Edits are accepted and echoed back.

use std::{cell::RefCell, num::NonZeroU64};

use kr_core::{
    core::{
        flags::{Flag, Flags},
        ids::{PrivacyFeatureId, SearchEngineId},
        result::Result,
    },
    model::{
        browser_services::{DefaultBrowserFlag, SearchEngine, SearchEngineFlag},
        browser_settings::{
            BrowserSetting, BrowserSettingsSnapshot, NewTabStart, SettingsAction, SettingsControl,
            Startup,
        },
        privacy_features::{PrivacyFeature, PrivacyFeatureFlag, PrivacyFeatureGroup, PrivacyRisk},
        settings::ShortcutCommand,
    },
    state::store::{Changes, Store},
};

const CONTROLS: &[SettingsControl] = &[
    SettingsControl::DefaultBrowser,
    SettingsControl::Startup,
    SettingsControl::Profile,
    SettingsControl::DownloadLocation,
    SettingsControl::AskDownloadLocation,
    SettingsControl::Version,
    SettingsControl::Search,
    SettingsControl::ReleaseNotes,
    SettingsControl::ArchiveInactiveTabs,
    SettingsControl::InboxPreviews,
    SettingsControl::KryptonServices,
    SettingsControl::Bangs,
    SettingsControl::NewTabStart,
];

/// The optional feature that turns the assistant on.
pub(crate) const ASSISTANT_SWITCH: u64 = 14;

const ACTIONS: &[SettingsAction] = &[
    SettingsAction::MakeDefault,
    SettingsAction::ChooseDownloadFolder,
    SettingsAction::ManageStartup,
    SettingsAction::Import,
    SettingsAction::Performance,
    SettingsAction::System,
    SettingsAction::Reset,
    SettingsAction::ManageProfile,
    SettingsAction::AddProfile,
    SettingsAction::ProfilePicker,
    SettingsAction::Fonts,
    SettingsAction::ClearData,
    SettingsAction::Cookies,
    SettingsAction::Security,
    SettingsAction::PrivacyServices,
    SettingsAction::ManageSearch,
    SettingsAction::Downloads,
    SettingsAction::Languages,
    SettingsAction::Accessibility,
    SettingsAction::About,
    SettingsAction::Credits,
    SettingsAction::License,
    SettingsAction::BrowserSettings,
];

const ENGINES: &[(&str, &str)] = &[
    ("Example Search", "example"),
    ("Docs Search", "docs"),
    ("Local Search", "local"),
];

const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Tabs", "New tab", "Ctrl+T"),
    ("Tabs", "Close tab", "Ctrl+W"),
    ("Tabs", "Reopen closed tab", "Ctrl+Shift+T"),
    ("Window", "Toggle sidebar", "Ctrl+Alt+S"),
    ("Page", "Find in page", "Ctrl+F"),
];

/// Browser-owned settings and their current values.
pub(crate) struct FakeSettings {
    snapshot: RefCell<BrowserSettingsSnapshot>,
    engine: RefCell<usize>,
}

impl Default for FakeSettings {
    fn default() -> Self {
        Self {
            snapshot: RefCell::new(BrowserSettingsSnapshot {
                revision: 1,
                controls: all(CONTROLS),
                actions: all(ACTIONS),
                startup: Startup::Continue,
                profile_name: "Preview".to_owned(),
                download_location: "Downloads".to_owned(),
                product: "Krypton".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                platform: std::env::consts::OS.to_owned(),
                krypton_services: true,
                bangs: true,
                ..BrowserSettingsSnapshot::default()
            }),
            engine: RefCell::new(0),
        }
    }
}

impl FakeSettings {
    /// Publishes every value to a new session.
    pub(crate) fn seed(&self, store: &mut Store) -> Result<Changes> {
        let mut changes = store.set_browser_settings(self.snapshot.borrow().clone())?;
        changes |= store.set_default_browser(DefaultBrowserFlag::CanSet.into())?;
        changes |= self.publish_engines(store)?;
        for feature in privacy_features().chain(assistant_feature()) {
            changes |= store.upsert_privacy_feature(feature)?;
        }
        changes |= store.set_shortcuts(shortcuts());
        Ok(changes)
    }

    /// Accepts an edit and publishes the new value.
    pub(crate) fn edit(
        &self,
        store: &mut Store,
        request: NonZeroU64,
        setting: BrowserSetting,
        value: u32,
    ) -> Result<Changes> {
        let mut snapshot = self.snapshot.borrow_mut();
        snapshot.revision += 1;
        match setting {
            BrowserSetting::Startup => {
                snapshot.startup = match value {
                    0 => Startup::NewTab,
                    1 => Startup::Continue,
                    _ => Startup::SpecificPages,
                }
            }
            BrowserSetting::AskDownloadLocation => snapshot.ask_download_location = value != 0,
            BrowserSetting::ReleaseNotes => snapshot.show_release_notes = value != 0,
            BrowserSetting::ArchiveInactiveTabs => snapshot.archive_inactive_tabs = value,
            BrowserSetting::InboxPreviews => snapshot.inbox_previews = value != 0,
            BrowserSetting::LegacyInterface => snapshot.legacy_interface = value != 0,
            BrowserSetting::KryptonServices => snapshot.krypton_services = value != 0,
            BrowserSetting::Bangs => snapshot.bangs = value != 0,
            BrowserSetting::NewTabStart => {
                snapshot.new_tab_start = NewTabStart::from_raw(value).unwrap_or_default();
            }
        }
        let changes = store.set_browser_settings(snapshot.clone())?;
        Ok(changes | store.complete_settings_operation(request, true).changes)
    }

    /// Makes `engine` the default.
    pub(crate) fn choose_engine(
        &self,
        store: &mut Store,
        engine: SearchEngineId,
    ) -> Result<Changes> {
        if let Some(index) = (0..ENGINES.len()).find(|&index| engine_id(index) == Some(engine)) {
            *self.engine.borrow_mut() = index;
        }
        self.publish_engines(store)
    }

    fn publish_engines(&self, store: &mut Store) -> Result<Changes> {
        let chosen = *self.engine.borrow();
        let mut changes = Changes::EMPTY;
        for ((index, &(name, keyword)), order) in ENGINES.iter().enumerate().zip(0..) {
            let Some(id) = engine_id(index) else { continue };
            let mut flags = Flags::EMPTY;
            flags.set(SearchEngineFlag::Default, index == chosen);
            changes |= store.upsert_search_engine(SearchEngine {
                id,
                flags,
                order,
                name: name.to_owned(),
                keyword: keyword.to_owned(),
                icon: None,
                in_address_menu: true,
            })?;
        }
        Ok(changes)
    }
}

fn engine_id(index: usize) -> Option<SearchEngineId> {
    SearchEngineId::from_raw(u64::try_from(index).ok()? + 1)
}

fn all<F: Flag + Copy>(values: &[F]) -> Flags<F> {
    let mut flags = Flags::EMPTY;
    for &value in values {
        flags.set(value, true);
    }
    flags
}

fn privacy_features() -> impl Iterator<Item = PrivacyFeature> {
    [
        (
            "Search suggestions",
            PrivacyFeatureGroup::Remote,
            PrivacyRisk::Low,
            true,
        ),
        (
            "Find devices on this network",
            PrivacyFeatureGroup::LocalNetwork,
            PrivacyRisk::Moderate,
            false,
        ),
        (
            "Voice typing",
            PrivacyFeatureGroup::OnDevice,
            PrivacyRisk::None,
            true,
        ),
    ]
    .into_iter()
    .zip(1..)
    .filter_map(|((title, group, risk, enabled), order)| {
        let mut flags = Flags::EMPTY;
        flags.set(PrivacyFeatureFlag::Enabled, enabled);
        Some(PrivacyFeature {
            id: PrivacyFeatureId::from_raw(order.into())?,
            group,
            risk,
            flags,
            order,
            title: title.to_owned(),
            summary: "A short line about what this feature does.".to_owned(),
            data_shared: "What it sends, and to whom.".to_owned(),
            risk_detail: "What that could reveal.".to_owned(),
            when_off: "What stops working.".to_owned(),
            manage_url: String::new(),
        })
    })
}

/// The switch of the assistant, which has a page of its own.
fn assistant_feature() -> Option<PrivacyFeature> {
    Some(PrivacyFeature {
        id: PrivacyFeatureId::from_raw(ASSISTANT_SWITCH)?,
        group: PrivacyFeatureGroup::Remote,
        risk: PrivacyRisk::Moderate,
        flags: PrivacyFeatureFlag::Enabled.into(),
        order: 0,
        title: "Use AI".to_owned(),
        summary: "Ask questions in the search bar and on the new tab page.".to_owned(),
        data_shared: "Your questions, and the pages you attach to them.".to_owned(),
        risk_detail: "The provider you connect can keep what you send it.".to_owned(),
        when_off: "Krypton contacts no provider, and no chat can start.".to_owned(),
        manage_url: String::new(),
    })
}

fn shortcuts() -> Vec<ShortcutCommand> {
    SHORTCUTS
        .iter()
        .zip(1..)
        .map(|(&(group, label, binding), id)| ShortcutCommand {
            id,
            group: group.to_owned(),
            label: label.to_owned(),
            defaults: vec![binding.to_owned()],
            binding: binding.to_owned(),
        })
        .collect()
}

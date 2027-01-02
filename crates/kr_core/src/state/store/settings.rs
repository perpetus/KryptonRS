//! Settings, browser services, import sources, and shortcuts mutations on [`Store`].

use std::num::NonZeroU64;

use crate::{
    core::{
        flags::Flags,
        ids::{ImportSourceId, SearchEngineId},
        result::{Error, ErrorCode, Result},
    },
    model::{
        appearance::{AppearanceEdit, AppearanceFlag, AppearancePrefs},
        browser_services::{DefaultBrowserFlag, SearchEngine},
        browser_settings::{
            BrowserSetting, BrowserSettingValue, BrowserSettingsSnapshot, NewTabStart,
            SettingsAction, SettingsControl,
        },
        layout::LayoutPrefs,
        onboarding::{ImportProgress, ImportSource},
        settings::{LayoutChoice, LayoutEdit, SettingsSection, ShortcutCommand},
    },
    presentation::settings::{
        appearance::edit_appearance,
        entries::SETTINGS_ENTRIES,
        layout::{LayoutOption, edit_layout, layout_option_available, select_layout},
    },
    state::{
        browser_settings_state::SettingsOperation,
        settings_state::SettingsCapabilities,
        store::{Changes, Dirty, Store, change},
    },
};

/// Result of completing a browser settings operation (`CompleteSettingsOperation`,
/// `browser_settings_controller.cpp:91-108`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsCompletion {
    pub changes: Changes,
    /// True when a browser-page navigation action succeeded for the currently
    /// open Settings window and should dismiss Settings.
    pub dismiss_settings: bool,
}

/// Host capability snapshot mirrored into `SettingsState` and
/// `BrowserSettingsState` before opening or presenting Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsHostCapabilities {
    pub appearance_editable: bool,
    pub look_editable: bool,
    pub layout_editable: bool,
    pub browser_editable: bool,
    pub actionable: bool,
    pub default_actionable: bool,
    pub shortcuts_available: bool,
    pub sleep_available: bool,
    pub capabilities: SettingsCapabilities,
}

impl Store {
    /// Applies a browser-owned Settings snapshot (`shell.cpp` / `browser_settings_controller.cpp:85-90`).
    pub fn set_browser_settings(&mut self, snapshot: BrowserSettingsSnapshot) -> Result<Changes> {
        let prev = self.browser_settings.revision;
        self.browser_settings.apply(snapshot)?;
        Ok(change(
            Dirty::Settings,
            self.browser_settings.revision != prev,
        ))
    }

    /// Completes an outstanding browser setting edit or action (`browser_settings_controller.cpp:91-108`).
    #[must_use]
    pub fn complete_settings_operation(
        &mut self,
        request: NonZeroU64,
        success: bool,
    ) -> SettingsCompletion {
        let prev = self.browser_settings.revision;
        let dismiss_settings = success
            && self.settings.open
            && self.browser_settings.action.is_some_and(|action| {
                action.request == request
                    && action.open_serial == self.settings.open_serial
                    && !matches!(
                        action.value,
                        SettingsAction::MakeDefault | SettingsAction::ChooseDownloadFolder
                    )
            });
        self.browser_settings.complete(request, success);
        SettingsCompletion {
            changes: change(Dirty::Settings, self.browser_settings.revision != prev),
            dismiss_settings,
        }
    }

    /// Updates or inserts a browser-published search engine.
    pub fn upsert_search_engine(&mut self, engine: SearchEngine) -> Result<Changes> {
        let id = engine.id;
        let is_default = engine
            .flags
            .has(crate::model::browser_services::SearchEngineFlag::Default);
        self.browser_services.upsert_search_engine(engine)?;
        if self.browser_settings.pending_engine == Some(id) || is_default {
            self.browser_settings.pending_engine = None;
        }
        Ok(self.search_engines_changed())
    }

    /// Removes a browser-published search engine.
    pub fn remove_search_engine(&mut self, id: SearchEngineId) -> Result<Changes> {
        self.browser_services.remove_search_engine(id)?;
        if self.onboarding.draft.engine == Some(id) {
            self.onboarding.draft.engine = None;
        }
        if self.browser_settings.pending_engine == Some(id) {
            self.browser_settings.pending_engine = None;
        }
        Ok(self.search_engines_changed())
    }

    fn search_engines_changed(&self) -> Changes {
        Changes::from(Dirty::Settings)
            | Dirty::Onboarding.into()
            | change(Dirty::CommandBar, self.command_bar.open)
    }

    /// Updates authoritative default-browser status flags.
    pub fn set_default_browser(&mut self, flags: Flags<DefaultBrowserFlag>) -> Result<Changes> {
        self.browser_services.set_default_browser(flags)?;
        if !flags.has(DefaultBrowserFlag::Pending) {
            self.onboarding.default_requested = false;
        }
        Ok(Changes::from(Dirty::Settings) | Dirty::Onboarding.into())
    }

    /// Updates or inserts an import source.
    pub fn upsert_import_source(&mut self, source: ImportSource) -> Result<Changes> {
        self.onboarding.upsert_import_source(source)?;
        Ok(Changes::from(Dirty::Onboarding) | Dirty::Settings.into())
    }

    /// Removes an import source.
    pub fn remove_import_source(&mut self, id: ImportSourceId) -> Result<Changes> {
        self.onboarding.remove_import_source(id)?;
        Ok(Changes::from(Dirty::Onboarding) | Dirty::Settings.into())
    }

    /// Applies browser import progress.
    pub fn set_import_progress(&mut self, progress: ImportProgress) -> Result<Changes> {
        self.onboarding.set_import_progress(progress)?;
        Ok(Changes::from(Dirty::Onboarding) | Dirty::Settings.into())
    }

    /// Replaces the host-supplied keyboard shortcuts catalog (`settings_abi.cpp`).
    #[must_use]
    pub fn set_shortcuts(&mut self, commands: Vec<ShortcutCommand>) -> Changes {
        if self.browser_settings.shortcuts == commands {
            return Changes::EMPTY;
        }
        self.browser_settings.shortcuts = commands;
        self.browser_settings.shortcuts_revision =
            self.browser_settings.shortcuts_revision.wrapping_add(1);
        Dirty::Settings.into()
    }

    /// Replaces the local translation and voice-typing model catalog (`settings_abi.cpp`).
    #[must_use]
    pub fn set_local_models(
        &mut self,
        state: crate::model::local_models::LocalModelsState,
    ) -> Changes {
        if self.local_models == state {
            return Changes::EMPTY;
        }
        self.local_models = state;
        Dirty::Settings.into()
    }

    /// Updates host edit capabilities mirrored into `SettingsState` and `BrowserSettingsState`.
    #[must_use]
    pub fn sync_settings_capabilities(&mut self, host: SettingsHostCapabilities) -> Changes {
        let mut changed = self.settings.appearance_editable != host.appearance_editable;
        if changed {
            self.settings.appearance_editable = host.appearance_editable;
            self.settings.icon_pack_editable &= host.appearance_editable;
        }
        if self.settings.look_editable != host.look_editable {
            self.settings.look_editable = host.look_editable;
            changed = true;
        }
        if self.settings.layout_editable != host.layout_editable {
            self.settings.layout_editable = host.layout_editable;
            changed = true;
        }
        if self.settings.capabilities != host.capabilities {
            self.settings.set_capabilities(host.capabilities);
            changed = true;
        }
        let browser_changed = self.browser_settings.editable != host.browser_editable
            || self.browser_settings.actionable != host.actionable
            || self.browser_settings.default_actionable != host.default_actionable
            || self.browser_settings.shortcuts_available != host.shortcuts_available
            || self.browser_settings.sleep_available != host.sleep_available;
        if browser_changed {
            self.browser_settings.editable = host.browser_editable;
            self.browser_settings.actionable = host.actionable;
            self.browser_settings.default_actionable = host.default_actionable;
            self.browser_settings.shortcuts_available = host.shortcuts_available;
            self.browser_settings.sleep_available = host.sleep_available;
            self.browser_settings.revision = self.browser_settings.revision.wrapping_add(1);
            changed = true;
        }
        change(Dirty::Settings, changed)
    }

    /// Validates and opens Settings to `section` (`Shell::ShowSettings`, `settings_controller.cpp:69-121`).
    pub fn open_settings(
        &mut self,
        requested: Option<SettingsSection>,
        appearance_editable: bool,
        layout_editable: bool,
        shortcuts_available: bool,
    ) -> Result<(Changes, Option<SettingsSection>, SettingsSection)> {
        if self.onboarding.open {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Onboarding is showing",
            ));
        }
        let section = requested.unwrap_or(self.settings.section);
        let containers_available = self
            .containers
            .primary_profile
            .and_then(|id| self.containers.catalog(id))
            .is_some_and(|catalog| catalog.available);
        if section == SettingsSection::Containers && !containers_available {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Containers are unavailable",
            ));
        }
        if section == SettingsSection::Sync && !self.settings.capabilities.sync_available {
            return Err(Error::new(ErrorCode::Unsupported, "Sync is unavailable"));
        }
        if section == SettingsSection::Assistant && !self.agent.offered() {
            return Err(Error::new(ErrorCode::Unsupported, "AI is unavailable"));
        }
        if section == SettingsSection::KeyboardShortcuts && !shortcuts_available {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Shortcut editing is unavailable",
            ));
        }
        if section == SettingsSection::BrowserIcon
            && !self
                .settings
                .appearance()
                .flags
                .has(AppearanceFlag::BrowserIconAvailable)
        {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Browser icon selection unavailable",
            ));
        }
        let previous = self.settings.open.then_some(self.settings.section);
        let mut changes = self.dismiss_switcher()
            | self.dismiss_preview()
            | self.close_address()
            | self.close_editors(super::appearance_editors::AppearanceDismissalSource::Settings);
        self.settings
            .open(section, appearance_editable, layout_editable);
        changes |= Dirty::Settings.into();
        Ok((changes, previous, section))
    }

    /// Closes the Settings window (`Shell::OnSettingsDismissed`, `settings_controller.cpp:122-135`).
    #[must_use]
    pub fn close_settings(&mut self) -> (Changes, Option<SettingsSection>) {
        let previous = self.settings.open.then_some(self.settings.section);
        let closed = self.settings.close();
        (change(Dirty::Settings, closed), previous)
    }

    /// Whether deactivation should dismiss Settings (`Shell::OnSettingsDeactivated`,
    /// `settings_controller.cpp:136-146`).
    #[must_use]
    pub fn should_dismiss_settings_on_deactivate(&self) -> bool {
        if !self.settings.open {
            return false;
        }
        self.browser_settings
            .action
            .is_none_or(|action| action.open_serial != self.settings.open_serial)
    }

    /// Switches Settings to `section` if currently open and allowed (`settings_controller.cpp:147-173`).
    #[must_use]
    pub fn select_settings_section(
        &mut self,
        section: SettingsSection,
        shortcuts_available: bool,
    ) -> (Changes, Option<SettingsSection>) {
        if !self.settings.open || section == self.settings.section {
            return (Changes::EMPTY, None);
        }
        let containers_available = self
            .containers
            .primary_profile
            .and_then(|id| self.containers.catalog(id))
            .is_some_and(|catalog| catalog.available);
        if (section == SettingsSection::Containers && !containers_available)
            || (section == SettingsSection::BrowserIcon
                && !self
                    .settings
                    .appearance()
                    .flags
                    .has(AppearanceFlag::BrowserIconAvailable))
            || (section == SettingsSection::Sync && !self.settings.capabilities.sync_available)
            || (section == SettingsSection::Assistant && !self.agent.offered())
            || (section == SettingsSection::KeyboardShortcuts && !shortcuts_available)
        {
            return (Changes::EMPTY, None);
        }
        let previous = self.settings.section;
        let changed = self.settings.select_section(section);
        (
            change(Dirty::Settings, changed),
            changed.then_some(previous),
        )
    }

    /// Toggles collapsed state of the Settings navigation pane.
    #[must_use]
    pub fn set_settings_navigation_collapsed(&mut self, collapsed: bool) -> Changes {
        if !self.settings.open || self.settings.navigation_collapsed == collapsed {
            return Changes::EMPTY;
        }
        self.settings.set_navigation_collapsed(collapsed);
        Dirty::Settings.into()
    }

    /// Computes updated `AppearancePrefs` for one Settings edit, respecting section
    /// and capability guards (`Shell::OnAppearanceEdited`, `settings_controller.cpp:181-198`).
    #[must_use]
    pub fn plan_appearance_edit(&self, edit: AppearanceEdit) -> Option<AppearancePrefs> {
        if matches!(edit, AppearanceEdit::IconPack(_)) && !self.settings.icon_pack_editable {
            return None;
        }
        let required_section = match edit {
            AppearanceEdit::NewTabBehavior(_) => SettingsSection::General,
            AppearanceEdit::BrowserIcon(_) => SettingsSection::BrowserIcon,
            AppearanceEdit::ShortcutSymbols(_) => SettingsSection::KeyboardShortcuts,
            AppearanceEdit::ShowDefaultContainerMarkers(_) => SettingsSection::Containers,
            AppearanceEdit::ColorScheme(_)
            | AppearanceEdit::MenuMaterial(_)
            | AppearanceEdit::HoverImages(_)
            | AppearanceEdit::HoverMemory(_)
            | AppearanceEdit::IconPack(_)
            | AppearanceEdit::GlassMode(_)
            | AppearanceEdit::SearchBarBehavior(_)
            | AppearanceEdit::SearchBarMenuBackdrop(_)
            | AppearanceEdit::ShowAddressGlow(_)
            | AppearanceEdit::SwitcherAwakeOnly(_)
            | AppearanceEdit::GraySleepingTabs(_)
            | AppearanceEdit::ShowShadows(_)
            | AppearanceEdit::WindowMaterial(_)
            | AppearanceEdit::TwoToneIcons(_)
            | AppearanceEdit::WindowsAccent(_)
            | AppearanceEdit::MenuDensity(_)
            | AppearanceEdit::CornerStyle(_)
            | AppearanceEdit::RowHeight(_)
            | AppearanceEdit::ReduceMotion(_)
            | AppearanceEdit::AnimationSpeed(_)
            | AppearanceEdit::InterfaceFontSize(_)
            | AppearanceEdit::ChromeOpacity(_) => SettingsSection::Appearance,
        };
        if !self.settings.open
            || self.settings.section != required_section
            || !self.settings.appearance_editable
        {
            return None;
        }
        let current = *self.settings.appearance();
        let next = edit_appearance(current, edit).ok()?;
        (next != current).then_some(next)
    }

    /// Computes updated `LayoutPrefs` for selecting a Settings layout card
    /// (`Shell::OnSettingsLayoutSelected`, `settings_controller.cpp:206-215`).
    #[must_use]
    pub fn plan_settings_layout_choice(&self, choice: LayoutChoice) -> Option<LayoutPrefs> {
        if !self.settings.open
            || self.settings.section != SettingsSection::Appearance
            || !self.settings.layout_editable
        {
            return None;
        }
        let current = *self.window.prefs();
        let next = select_layout(current, choice);
        (next.flags != current.flags).then_some(next)
    }

    /// Computes updated `LayoutPrefs` for one Settings layout toggle/choice
    /// (`Shell::OnSettingsLayoutEdited`, `settings_controller.cpp:216-238`).
    #[must_use]
    pub fn plan_settings_layout_edit(&self, edit: LayoutEdit) -> Option<LayoutPrefs> {
        let option = option_for_layout_edit(edit);
        let required_section = match edit {
            LayoutEdit::QuickWindowForExternalLinks(_)
            | LayoutEdit::QuickWindowGlobalShortcut(_)
            | LayoutEdit::GlanceShiftClick(_)
            | LayoutEdit::GlanceCrossSite(_) => SettingsSection::Links,
            LayoutEdit::WorkspaceSwipe(_) => SettingsSection::Workspaces,
            LayoutEdit::NewTabsAtTop(_) | LayoutEdit::MiddleClickSleep(_) => {
                SettingsSection::General
            }
            LayoutEdit::SeamlessToolbar(_)
            | LayoutEdit::SidebarRight(_)
            | LayoutEdit::CenteredAddress(_)
            | LayoutEdit::MinimalAddress(_)
            | LayoutEdit::RoundedFrame(_)
            | LayoutEdit::PageMargins(_)
            | LayoutEdit::NarrowSidebarRail(_)
            | LayoutEdit::CompactMode(_)
            | LayoutEdit::PinTop(_)
            | LayoutEdit::PinSidebar(_) => SettingsSection::Appearance,
        };
        if !self.settings.open
            || self.settings.section != required_section
            || !self.settings.layout_editable
            || (matches!(edit, LayoutEdit::WorkspaceSwipe(_))
                && !self.settings.capabilities.workspace_switchable)
            || (matches!(edit, LayoutEdit::MiddleClickSleep(_))
                && !self.browser_settings.sleep_available)
            || !layout_option_available(self.window.prefs(), option)
        {
            return None;
        }
        let current = *self.window.prefs();
        let next = edit_layout(current, edit);
        (next.flags != current.flags).then_some(next)
    }

    /// Begins a pending browser setting edit and returns its request ID
    /// (`Shell::OnBrowserSettingEdited`, `browser_settings_controller.cpp:109-140`).
    #[must_use]
    pub fn begin_browser_setting_edit(
        &mut self,
        setting: BrowserSetting,
        raw_value: u32,
    ) -> Option<(NonZeroU64, Changes)> {
        let (required_section, max_value, typed_value) = match setting {
            BrowserSetting::Startup => (
                SettingsSection::General,
                2u32,
                match raw_value {
                    0 => BrowserSettingValue::Startup(
                        crate::model::browser_settings::Startup::NewTab,
                    ),
                    1 => BrowserSettingValue::Startup(
                        crate::model::browser_settings::Startup::Continue,
                    ),
                    2 => BrowserSettingValue::Startup(
                        crate::model::browser_settings::Startup::SpecificPages,
                    ),
                    _ => return None,
                },
            ),
            BrowserSetting::AskDownloadLocation => (
                SettingsSection::Downloads,
                1u32,
                BrowserSettingValue::AskDownloadLocation(raw_value != 0),
            ),
            BrowserSetting::ReleaseNotes => (
                SettingsSection::About,
                1u32,
                BrowserSettingValue::ReleaseNotes(raw_value != 0),
            ),
            BrowserSetting::ArchiveInactiveTabs => (
                SettingsSection::General,
                4u32,
                BrowserSettingValue::ArchiveInactiveTabs(raw_value),
            ),
            BrowserSetting::InboxPreviews => (
                SettingsSection::Appearance,
                1u32,
                BrowserSettingValue::InboxPreviews(raw_value != 0),
            ),
            BrowserSetting::LegacyInterface => (
                SettingsSection::Appearance,
                1u32,
                BrowserSettingValue::LegacyInterface(raw_value != 0),
            ),
            BrowserSetting::KryptonServices => (
                SettingsSection::Privacy,
                1u32,
                BrowserSettingValue::KryptonServices(raw_value != 0),
            ),
            BrowserSetting::Bangs => (
                SettingsSection::Search,
                1u32,
                BrowserSettingValue::Bangs(raw_value != 0),
            ),
            BrowserSetting::NewTabStart => (
                SettingsSection::General,
                2u32,
                BrowserSettingValue::NewTabStart(NewTabStart::from_raw(raw_value)?),
            ),
        };
        if !self.settings.open || self.settings.section != required_section || raw_value > max_value
        {
            return None;
        }
        let control = setting.control();
        let state = &self.browser_settings;
        if !state.supports_control(control)
            || !state.editable
            || state.managed(control)
            || state.pending(setting)
            || state.snapshot()?.value_of(setting) == typed_value
        {
            return None;
        }
        let request = self.browser_settings.next_request();
        self.browser_settings.set_pending(SettingsOperation {
            request,
            value: typed_value,
            open_serial: self.settings.open_serial,
        });
        self.browser_settings.error = false;
        self.browser_settings.revision = self.browser_settings.revision.wrapping_add(1);
        Some((request, Dirty::Settings.into()))
    }

    /// Begins a pending Settings host action (`Shell::OnSettingsAction`,
    /// `browser_settings_controller.cpp:141-187`).
    #[must_use]
    pub fn begin_settings_action(
        &mut self,
        action: SettingsAction,
    ) -> Option<(NonZeroU64, Changes)> {
        if !self.settings.open
            || !self.browser_settings.supports_action(action)
            || self.browser_settings.action.is_some()
        {
            return None;
        }
        if action == SettingsAction::ChooseDownloadFolder
            && self
                .browser_settings
                .managed(SettingsControl::DownloadLocation)
        {
            return None;
        }
        if action == SettingsAction::MakeDefault {
            let service = &self.browser_services;
            if !self.settings.capabilities.default_editable
                || !service.default_browser_known
                || !service.default_browser.has(DefaultBrowserFlag::CanSet)
                || service.default_browser.has_any(
                    Flags::from(DefaultBrowserFlag::IsDefault)
                        | DefaultBrowserFlag::Managed.into()
                        | DefaultBrowserFlag::Pending.into(),
                )
                || self
                    .browser_settings
                    .managed(SettingsControl::DefaultBrowser)
            {
                return None;
            }
        }
        let section = self.settings.section;
        let valid_section = action == SettingsAction::BrowserSettings
            || (action == SettingsAction::MakeDefault && section == SettingsSection::General)
            || (action == SettingsAction::ChooseDownloadFolder
                && section == SettingsSection::Downloads)
            || SETTINGS_ENTRIES.iter().any(|entry| {
                entry.section == section
                    && entry.kind
                        == crate::presentation::settings::entries::SettingsEntryKind::Action(action)
            });
        if !valid_section {
            return None;
        }
        let request = self.browser_settings.next_request();
        self.browser_settings.action = Some(SettingsOperation {
            request,
            value: action,
            open_serial: self.settings.open_serial,
        });
        self.browser_settings.error = false;
        self.browser_settings.revision = self.browser_settings.revision.wrapping_add(1);
        Some((request, Dirty::Settings.into()))
    }

    /// Begins a default search-engine change (`Shell::OnSettingsSearchEngine`,
    /// `browser_settings_controller.cpp:188-213`).
    #[must_use]
    pub fn begin_search_engine_change(&mut self, engine: SearchEngineId) -> Option<Changes> {
        if !self.settings.open
            || self.settings.section != SettingsSection::Search
            || !self.browser_services.engines_editable
            || !self
                .browser_settings
                .supports_control(SettingsControl::Search)
            || self.browser_services.search_managed()
            || self.browser_services.find_search_engine(engine).is_none()
            || self.browser_services.default_engine() == Some(engine)
            || self.browser_settings.pending_engine.is_some()
            || self.browser_settings.managed(SettingsControl::Search)
        {
            return None;
        }
        self.browser_settings.pending_engine = Some(engine);
        self.browser_settings.error = false;
        self.browser_settings.revision = self.browser_settings.revision.wrapping_add(1);
        Some(Dirty::Settings.into())
    }

    /// Clears a rejected search-engine request.
    #[must_use]
    pub fn fail_search_engine_change(&mut self) -> Changes {
        self.browser_settings.pending_engine = None;
        self.browser_settings.error = true;
        self.browser_settings.revision = self.browser_settings.revision.wrapping_add(1);
        Dirty::Settings.into()
    }
}

const fn option_for_layout_edit(edit: LayoutEdit) -> LayoutOption {
    match edit {
        LayoutEdit::SeamlessToolbar(_) => LayoutOption::SeamlessToolbar,
        LayoutEdit::SidebarRight(_) => LayoutOption::SidebarRight,
        LayoutEdit::CenteredAddress(_) => LayoutOption::CenteredAddress,
        LayoutEdit::MinimalAddress(_) => LayoutOption::MinimalAddress,
        LayoutEdit::RoundedFrame(_) => LayoutOption::RoundedFrame,
        LayoutEdit::PageMargins(_) => LayoutOption::PageMargins,
        LayoutEdit::NarrowSidebarRail(_) => LayoutOption::NarrowSidebarRail,
        LayoutEdit::CompactMode(_) => LayoutOption::CompactMode,
        LayoutEdit::PinTop(_) => LayoutOption::PinTop,
        LayoutEdit::PinSidebar(_) => LayoutOption::PinSidebar,
        LayoutEdit::WorkspaceSwipe(_) => LayoutOption::WorkspaceSwipe,
        LayoutEdit::NewTabsAtTop(_) => LayoutOption::NewTabsAtTop,
        LayoutEdit::MiddleClickSleep(_) => LayoutOption::MiddleClickSleep,
        LayoutEdit::QuickWindowForExternalLinks(_) => LayoutOption::QuickWindowForExternalLinks,
        LayoutEdit::QuickWindowGlobalShortcut(_) => LayoutOption::QuickWindowGlobalShortcut,
        LayoutEdit::GlanceShiftClick(_) => LayoutOption::GlanceShiftClick,
        LayoutEdit::GlanceCrossSite(_) => LayoutOption::GlanceCrossSite,
    }
}

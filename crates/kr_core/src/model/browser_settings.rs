use crate::core::flags::{Flag, Flags};

/// An editable browser preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum BrowserSetting {
    Startup = 0,
    AskDownloadLocation = 1,
    ReleaseNotes = 2,
    ArchiveInactiveTabs = 3,
    InboxPreviews = 4,
    /// Which interface module the next start loads.
    LegacyInterface = 5,
    /// Krypton's own services as a whole.
    KryptonServices = 6,
    /// `!bang` shortcuts in the address field. Off while services are off.
    Bangs = 7,
    /// What the search bar of a new tab starts with.
    NewTabStart = 8,
}

/// What the search bar of a new tab starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum NewTabStart {
    #[default]
    Search = 0,
    Chat = 1,
    LastUsed = 2,
}

impl NewTabStart {
    #[must_use]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Search),
            1 => Some(Self::Chat),
            2 => Some(Self::LastUsed),
            _ => None,
        }
    }
}

/// Intent advertised by the browser settings host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SettingsAction {
    MakeDefault = 0,
    ChooseDownloadFolder = 1,
    ManageStartup = 2,
    Import = 3,
    Performance = 4,
    System = 5,
    Reset = 6,
    ManageProfile = 7,
    AddProfile = 8,
    ProfilePicker = 9,
    Fonts = 10,
    ClearData = 11,
    Cookies = 12,
    Security = 13,
    PrivacyServices = 14,
    ManageSearch = 15,
    Downloads = 16,
    Languages = 17,
    Accessibility = 18,
    About = 19,
    Credits = 20,
    License = 21,
    BrowserSettings = 22,
    LocalModels = 23,
    /// Offered only while a change needs a restart.
    Restart = 24,
}

impl Flag for SettingsAction {
    fn bits(self) -> u32 {
        1 << self as u32
    }
}

/// A settings control that can be available or managed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SettingsControl {
    DefaultBrowser = 0,
    Startup = 1,
    Profile = 2,
    DownloadLocation = 3,
    AskDownloadLocation = 4,
    Version = 5,
    Search = 6,
    ReleaseNotes = 7,
    ArchiveInactiveTabs = 8,
    InboxPreviews = 9,
    LegacyInterface = 10,
    KryptonServices = 11,
    Bangs = 12,
    NewTabStart = 13,
}

impl Flag for SettingsControl {
    fn bits(self) -> u32 {
        1 << self as u32
    }
}

impl BrowserSetting {
    /// Control that displays the preference.
    #[must_use]
    pub const fn control(self) -> SettingsControl {
        match self {
            Self::Startup => SettingsControl::Startup,
            Self::AskDownloadLocation => SettingsControl::AskDownloadLocation,
            Self::ReleaseNotes => SettingsControl::ReleaseNotes,
            Self::ArchiveInactiveTabs => SettingsControl::ArchiveInactiveTabs,
            Self::InboxPreviews => SettingsControl::InboxPreviews,
            Self::LegacyInterface => SettingsControl::LegacyInterface,
            Self::KryptonServices => SettingsControl::KryptonServices,
            Self::Bangs => SettingsControl::Bangs,
            Self::NewTabStart => SettingsControl::NewTabStart,
        }
    }
}

/// Which pages the browser opens on startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Startup {
    #[default]
    NewTab,
    Continue,
    SpecificPages,
}

/// Browser-owned preferences and strings for the Settings panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSettingsSnapshot {
    pub revision: u64,
    pub controls: Flags<SettingsControl>,
    pub managed: Flags<SettingsControl>,
    pub actions: Flags<SettingsAction>,
    pub startup: Startup,
    pub ask_download_location: bool,
    pub profile_name: String,
    pub download_location: String,
    pub product: String,
    pub version: String,
    pub build: String,
    pub base_product: String,
    pub base_version: String,
    pub engine_product: String,
    pub engine_version: String,
    pub platform: String,
    pub show_release_notes: bool,
    pub archive_inactive_tabs: u32,
    pub inbox_previews: bool,
    pub legacy_interface: bool,
    pub krypton_services: bool,
    pub bangs: bool,
    pub new_tab_start: NewTabStart,
}

impl Default for BrowserSettingsSnapshot {
    fn default() -> Self {
        Self {
            revision: 0,
            controls: Flags::EMPTY,
            managed: Flags::EMPTY,
            actions: Flags::EMPTY,
            startup: Startup::NewTab,
            ask_download_location: false,
            profile_name: String::new(),
            download_location: String::new(),
            product: String::new(),
            version: String::new(),
            build: String::new(),
            base_product: String::new(),
            base_version: String::new(),
            engine_product: String::new(),
            engine_version: String::new(),
            platform: String::new(),
            show_release_notes: true,
            archive_inactive_tabs: 0,
            inbox_previews: false,
            legacy_interface: false,
            krypton_services: false,
            bangs: false,
            new_tab_start: NewTabStart::Search,
        }
    }
}

/// A typed value to compare against the browser's acknowledgement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSettingValue {
    Startup(Startup),
    AskDownloadLocation(bool),
    ReleaseNotes(bool),
    ArchiveInactiveTabs(u32),
    InboxPreviews(bool),
    LegacyInterface(bool),
    KryptonServices(bool),
    Bangs(bool),
    NewTabStart(NewTabStart),
}

impl BrowserSettingsSnapshot {
    /// Returns the confirmed value for one setting.
    #[must_use]
    pub const fn value_of(&self, setting: BrowserSetting) -> BrowserSettingValue {
        match setting {
            BrowserSetting::Startup => BrowserSettingValue::Startup(self.startup),
            BrowserSetting::AskDownloadLocation => {
                BrowserSettingValue::AskDownloadLocation(self.ask_download_location)
            }
            BrowserSetting::ReleaseNotes => {
                BrowserSettingValue::ReleaseNotes(self.show_release_notes)
            }
            BrowserSetting::ArchiveInactiveTabs => {
                BrowserSettingValue::ArchiveInactiveTabs(self.archive_inactive_tabs)
            }
            BrowserSetting::InboxPreviews => {
                BrowserSettingValue::InboxPreviews(self.inbox_previews)
            }
            BrowserSetting::LegacyInterface => {
                BrowserSettingValue::LegacyInterface(self.legacy_interface)
            }
            BrowserSetting::KryptonServices => {
                BrowserSettingValue::KryptonServices(self.krypton_services)
            }
            BrowserSetting::Bangs => BrowserSettingValue::Bangs(self.bangs),
            BrowserSetting::NewTabStart => BrowserSettingValue::NewTabStart(self.new_tab_start),
        }
    }
}

//! The per-shell model and scoped effects of browser and UI mutations.

mod address;
mod address_engines;
mod agent;
mod agent_programs;
mod appearance_editors;
mod browser_dialogs;
mod browser_tools;
mod chat_bar;
mod chat_pages;
mod chat_panel;
mod command_bar;
mod containers;
mod dictation;
mod downloads;
pub mod drag;
mod find_bar;
mod folders;
mod inbox;
mod library;
mod library_history;
mod library_media;
mod media;
mod menus;
mod multi_page;
mod navigation;
mod onboarding;
mod privacy;
mod settings;
mod start_page;
mod sync;
mod tab_search;
mod tabs;
mod window;
mod workspace;

use crate::{
    core::flags::{Flag, Flags},
    model::{
        boost::BoostEditorState, local_models::LocalModelsState, sync::SyncState,
        tab_switcher::TabSwitcherState, workspace_editor::WorkspaceEditorState,
    },
    state::{
        agent::AgentState,
        browser_dialogs::BrowserDialogsState,
        browser_services_state::BrowserServicesState,
        browser_settings_state::BrowserSettingsState,
        browser_tools::{PermissionsState, TasksState},
        chat_panel::ChatPanel,
        command_bar::CommandBarState,
        containers::ContainerState,
        dictation::DictationState,
        find_bar::FindBarState,
        folder_state::FolderState,
        image_store::{ImageChanges, ImageStore},
        inbox::InboxState,
        library::LibraryState,
        loading_state::NavigationState,
        multi_page_state::MultiPageState,
        onboarding_state::OnboardingState,
        privacy_features::PrivacyFeaturesState,
        settings_state::SettingsState,
        tab_previews::TabPreviewState,
        tabs::TabsState,
        theme_editor_state::WorkspaceThemesState,
        window::WindowChromeState,
        workspaces::WorkspacesState,
    },
};

use std::collections::VecDeque;

use crate::core::ids::TabId;

pub use address::AutomaticAddressFocus;
pub use agent::AgentUpdate;
pub use chat_bar::ChatStep;
pub use command_bar::{
    AddressEffects, AddressFocusEffects, AddressKeyAction, AddressQuery, AddressSelectionEffect,
    AddressStateSnapshot, AddressSubmitAction, FocusAddressPlan, LauncherAction, LauncherEffect,
    NativeFocusEffect, SuggestionSnapshotTarget,
};
pub use dictation::DictationEffects;
pub use drag::WorkspaceSwipe;
pub use library::{LIBRARY_TEXT_MAX_BYTES, LibraryRequest, LibraryVisibility};
pub use library_history::{
    LibraryFilterChange, LibraryHistoryFlag, LibraryHistoryQuery, history_sort_allowed,
};
pub use menus::{MenuRequest, MenuUpdate, OpenMenu};
pub use onboarding::{OnboardingRequest, OnboardingTheme, OnboardingUpdate};
pub use settings::{SettingsCompletion, SettingsHostCapabilities};
pub use window::{SidebarToggleOutcome, WindowUpdate};

/// The output groups that the shell observes after a mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Dirty {
    Tabs = 1 << 0,
    ActiveTab = 1 << 1,
    Spaces = 1 << 2,
    Nav = 1 << 3,
    Actions = 1 << 4,
    Theme = 1 << 5,
    Window = 1 << 6,
    Layout = 1 << 7,
    CommandBar = 1 << 8,
    Images = 1 << 9,
    Text = 1 << 10,
    TabPreview = 1 << 11,
    ThemeEditor = 1 << 12,
    Loading = 1 << 13,
    Settings = 1 << 14,
    WorkspaceEditor = 1 << 15,
    BrowserTools = 1 << 16,
    PrivacyFeatures = 1 << 17,
    Library = 1 << 18,
    Onboarding = 1 << 19,
    MultiPage = 1 << 20,
    TabSwitcher = 1 << 21,
    Agent = 1 << 22,
    PageColor = 1 << 23,
    Containers = 1 << 24,
    Inbox = 1 << 25,
    Dialogs = 1 << 26,
    FindBar = 1 << 27,
    /// What a tab shows changed, but not its place or the list:
    /// [`Store::take_detailed_tabs`] names the tabs.
    TabDetails = 1 << 28,
}

impl Flag for Dirty {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Changes returned by a single model operation.
pub type Changes = Flags<Dirty>;

/// The single model for one browser shell. Feature rules remain in their own
/// modules. The Store coordinates mutations that touch more than one feature.
#[derive(Debug, Default)]
pub struct Store {
    tabs: TabsState,
    detailed_tabs: Vec<TabId>,
    folders: FolderState,
    navigation: NavigationState,
    multi_page: MultiPageState,
    tab_preview: TabPreviewState,
    tab_switcher: TabSwitcherState,
    recent_tabs: VecDeque<TabId>,
    window: WindowChromeState,
    images: ImageStore,
    menus: menus::Menus,
    workspaces: WorkspacesState,
    workspace_editor: WorkspaceEditorState,
    themes: WorkspaceThemesState,
    boost: BoostEditorState,
    appearance_dismissals: appearance_editors::AppearanceDismissals,
    containers: ContainerState,
    inbox: InboxState,
    library: LibraryState,
    privacy_features: PrivacyFeaturesState,
    onboarding: OnboardingState,
    settings: SettingsState,
    browser_settings: BrowserSettingsState,
    browser_services: BrowserServicesState,
    local_models: LocalModelsState,
    sync: Option<SyncState>,
    tasks: TasksState,
    permissions: PermissionsState,
    dialogs: BrowserDialogsState,
    find_bar: FindBarState,
    command_bar: CommandBarState,
    agent: AgentState,
    chat_panel: ChatPanel,
    dictation: DictationState,
    address_tab_generation: u64,
    native_focus_serial: u64,
    presented: bool,
}

impl Store {
    /// Browser tab order, metadata and active selection.
    #[must_use]
    pub const fn tabs(&self) -> &TabsState {
        &self.tabs
    }

    /// Takes the tabs behind [`Dirty::TabDetails`] since the last call.
    pub fn take_detailed_tabs(&mut self) -> Vec<TabId> {
        std::mem::take(&mut self.detailed_tabs)
    }

    /// Browser folder metadata used by the tab and folder presenters.
    #[must_use]
    pub const fn folders(&self) -> &FolderState {
        &self.folders
    }

    /// Browser workspace order and active space.
    #[must_use]
    pub const fn workspaces(&self) -> &WorkspacesState {
        &self.workspaces
    }

    /// Local translation and voice-typing model catalog for Settings.
    #[must_use]
    pub const fn local_models(&self) -> &LocalModelsState {
        &self.local_models
    }

    /// Workspace theme snapshots and the open editor draft.
    #[must_use]
    pub const fn themes(&self) -> &WorkspaceThemesState {
        &self.themes
    }

    /// Browser split and glance state.
    #[must_use]
    pub const fn multi_page(&self) -> &MultiPageState {
        &self.multi_page
    }

    /// Tab bindings and workspace defaults for containers.
    #[must_use]
    pub const fn containers(&self) -> &ContainerState {
        &self.containers
    }

    /// Browser workspace editor, theme, and permission prompt state.
    /// Current workspace editor and any sidebar creation draft.
    #[must_use]
    pub const fn workspace_editor(&self) -> &WorkspaceEditorState {
        &self.workspace_editor
    }

    /// Browser tasks state and task-manager panel controls.
    #[must_use]
    pub const fn tasks(&self) -> &TasksState {
        &self.tasks
    }

    /// Site permission state and active browser permission prompt.
    #[must_use]
    pub const fn permissions(&self) -> &PermissionsState {
        &self.permissions
    }

    /// The browser's open messages and questions.
    #[must_use]
    pub const fn dialogs(&self) -> &BrowserDialogsState {
        &self.dialogs
    }

    /// The current native window state and saved chrome settings.
    #[must_use]
    pub const fn window(&self) -> &WindowChromeState {
        &self.window
    }

    /// Decoded browser images and their generations.
    #[must_use]
    pub const fn images(&self) -> &ImageStore {
        &self.images
    }

    /// Takes the images that came and went since the last call.
    pub fn take_image_changes(&mut self) -> ImageChanges {
        self.images.take_changes()
    }

    /// Active-page navigation and progress.
    #[must_use]
    pub const fn navigation(&self) -> &NavigationState {
        &self.navigation
    }

    /// Current tab preview, including its pending browser request.
    #[must_use]
    pub const fn tab_preview(&self) -> &TabPreviewState {
        &self.tab_preview
    }

    /// Current switcher interaction.
    #[must_use]
    pub const fn tab_switcher(&self) -> &TabSwitcherState {
        &self.tab_switcher
    }

    /// Recently active tabs in MRU order (most recent first, capped at 64).
    #[must_use]
    pub const fn recent_tabs(&self) -> &VecDeque<TabId> {
        &self.recent_tabs
    }

    /// Whether the command bar popup is currently open.
    #[must_use]
    pub const fn command_bar_open(&self) -> bool {
        self.command_bar.open
    }

    /// Host-backed browser preferences and effective Settings state.
    #[must_use]
    pub const fn settings(&self) -> &SettingsState {
        &self.settings
    }

    /// Browser-owned Settings snapshot, shortcuts, and pending edits.
    #[must_use]
    pub const fn browser_settings(&self) -> &BrowserSettingsState {
        &self.browser_settings
    }

    /// Browser-wide services (default browser state, search engines).
    #[must_use]
    pub const fn browser_services(&self) -> &BrowserServicesState {
        &self.browser_services
    }

    /// Onboarding and import source/progress state.
    #[must_use]
    pub const fn onboarding(&self) -> &OnboardingState {
        &self.onboarding
    }

    /// The browser increments this by changing active selection.
    #[must_use]
    pub const fn address_tab_generation(&self) -> u64 {
        self.address_tab_generation
    }

    /// Whether this shell is currently presented on a host frame.
    #[must_use]
    pub const fn presented(&self) -> bool {
        self.presented
    }

    /// Tracks the profile mounted on the frame and retires its transient menus on hide.
    #[must_use]
    pub fn set_presented(&mut self, presented: bool) -> MenuUpdate {
        self.presented = presented;
        if presented {
            return MenuUpdate::default();
        }
        MenuUpdate {
            closed: self.menus.retire(),
            changes: self.dismiss_switcher()
                | self.dismiss_preview()
                | self.dismiss_split_chooser()
                | self.close_address()
                | self.close_library()
                | self.close_inbox()
                | self.close_editors(appearance_editors::AppearanceDismissalSource::HideShell),
            ..MenuUpdate::default()
        }
    }

    fn close_address(&mut self) -> Changes {
        let changed = self.command_bar.open;
        self.command_bar.close();
        let focus_changed = self.navigation.set_address_focused(false);
        change(Dirty::CommandBar, changed || focus_changed) | change(Dirty::Loading, focus_changed)
    }

    fn close_library(&mut self) -> Changes {
        let changed = self.library.open;
        if changed {
            self.library.close();
        }
        change(Dirty::Library, changed)
    }

    fn close_editors(&mut self, source: appearance_editors::AppearanceDismissalSource) -> Changes {
        let boost_changes = self.retire_boost_draft(source);
        let theme_open = self.themes.editor().is_some();
        if let Some(theme) = self.themes.finish(true) {
            self.appearance_dismissals.theme = Some(theme);
        }
        let workspace_open = self.workspace_editor.open;
        if self.workspace_editor.sidebar_creation.is_some() {
            self.appearance_dismissals.space_draft = self.workspace_editor.value.id;
        }
        self.cancel_pending_space_draft();
        let layout = self.workspace_editor.close();
        boost_changes
            | change(Dirty::WorkspaceEditor, workspace_open)
            | change(Dirty::Layout, layout)
            | change(Dirty::ThemeEditor, theme_open)
            | change(Dirty::Theme, theme_open)
    }
}

fn change(group: Dirty, changed: bool) -> Changes {
    if changed {
        group.into()
    } else {
        Changes::EMPTY
    }
}

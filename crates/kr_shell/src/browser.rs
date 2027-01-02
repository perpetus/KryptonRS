//! Browser-intent boundary called by `kr_shell` views outside entity updates.

use std::num::{NonZeroU32, NonZeroU64};

use gpui::App;
use kr_core::{
    core::{
        flags::Flags,
        geometry::Rect,
        ids::{
            ActionId, DownloadId, ImportSourceId, LibraryItemId, MediaId, ProfileId,
            SearchEngineId, SpaceId, SplitGroupId, TabId, TaskId,
        },
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::{
        address::{AddressFlag, AddressSelection},
        address_key::{AddressKey, AddressModifier},
        browser_tools::PermissionDecision,
        containers::ContainerChoice,
        downloads::DownloadCommand,
        folder::FolderCommand,
        inbox::InboxCommand,
        layout::SidebarToggle,
        library::{LibraryCommand, LibrarySection},
        library_history::LibraryCapabilities,
        library_media::LibraryMediaView,
        media::MediaCommand,
        multi_page::{
            page_drag::TabPageDrag,
            split::{MAX_SPLIT_MEMBERS, SplitEdit, SplitLayout},
        },
        navigation::{Disposition, NavCommand},
        onboarding::{ImportData, OnboardingOutcome, OnboardingStep},
        routing::RoutingDraft,
        space::Space,
        tabs::TabFlag,
        window::{Anchor, WindowCommand},
        workspace_editor::WorkspaceEditKind,
    },
    state::store::{LibraryHistoryQuery, MenuRequest, drag::SplitDropCommand},
};

use crate::assistant::AssistantBrowser;

/// Multi-page host capability flags mirroring `KrMultiPageCapability` (`abi.h:1900-1909`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MultiPageCapabilities {
    pub splits: bool,
    pub glance: bool,
    pub snap_layouts: bool,
}

/// Multi-page host command mirroring `KrMultiPageCommand` (`abi.h:2102-2125`).
#[derive(Clone, Debug, PartialEq)]
pub enum MultiPageCommand {
    /// Creates or replaces a split group (`KR_MULTI_PAGE_NEW_SPLIT`).
    NewSplit {
        tab: TabId,
        members: [Option<TabId>; MAX_SPLIT_MEMBERS],
        layout: SplitLayout,
    },
    /// Edits an existing split group (`KR_MULTI_PAGE_EDIT_SPLIT`).
    EditSplit {
        tab: TabId,
        group: SplitGroupId,
        revision: u64,
        layout: SplitLayout,
        edit: SplitEdit,
    },
    /// Closes the active Glance overlay (`KR_MULTI_PAGE_CLOSE_GLANCE`).
    CloseGlance { tab: TabId },
    /// Promotes Glance into a regular tab (`KR_MULTI_PAGE_EXPAND_GLANCE`).
    ExpandGlance { tab: TabId },
    /// Splits Glance beside its parent tab (`KR_MULTI_PAGE_SPLIT_GLANCE`).
    SplitGlance { tab: TabId },
    /// Opens a link in Glance (`KR_MULTI_PAGE_OPEN_GLANCE`).
    OpenGlance { tab: TabId, url: String },
    /// Requests the split layout chooser (`KR_MULTI_PAGE_CHOOSE_SPLIT_LAYOUT`).
    ChooseSplitLayout { group: SplitGroupId, revision: u64 },
    /// Sets a split group's layout (`KR_MULTI_PAGE_SET_SPLIT_LAYOUT`).
    SetSplitLayout {
        group: SplitGroupId,
        revision: u64,
        layout: SplitLayout,
    },
}

impl From<SplitDropCommand> for MultiPageCommand {
    fn from(command: SplitDropCommand) -> Self {
        match command {
            SplitDropCommand::Create {
                dragged,
                members,
                layout,
            } => Self::NewSplit {
                tab: dragged,
                members,
                layout,
            },
            SplitDropCommand::Edit {
                tab,
                group,
                revision,
                layout,
                edit,
                ..
            } => Self::EditSplit {
                tab,
                group,
                revision,
                layout,
                edit,
            },
        }
    }
}

/// What the UI asks of the browser.
///
/// Requests arrive outside any shell update (`cx.defer`), so an implementation
/// may answer by updating the shell from inside the call.
pub trait Browser: AssistantBrowser {
    fn activate_tab(&self, tab: TabId, cx: &mut App);
    fn close_tab(&self, tab: TabId, cx: &mut App);
    fn new_tab(&self, cx: &mut App);

    /// Moves `tab` to `to_index` in `space` (`abi.h:2493`).
    fn move_tab(&self, _tab: TabId, _space: Option<SpaceId>, _to_index: usize, _cx: &mut App) {}

    /// Updates masked [`TabFlag`] bits on `tab` (`abi.h:2494-2497`).
    ///
    /// In Chromium (`browser_adapter.cc:2996-3001`), the echo back to `Store`
    /// is deferred on the session queue.
    fn set_tab_flags(
        &self,
        _tab: TabId,
        _mask: Flags<TabFlag>,
        _values: Flags<TabFlag>,
        _cx: &mut App,
    ) {
    }

    /// Navigates to `text` with `disposition` (`abi.h:2500`).
    fn navigate(&self, _text: &str, _disposition: Disposition, _cx: &mut App) {}

    /// Runs a page navigation command (`Back`, `Forward`, `Reload`, `Stop`, `Home`).
    fn nav_command(&self, _command: NavCommand, _cx: &mut App) {}

    /// Pointer click on the inline address bar pill (`OnAddressPointerRequested`).
    fn request_address(&self, _cx: &mut App) {}

    /// Opens the address input and then its editing flyout at a frame-client point.
    fn request_address_edit_menu(&self, _position: Rect, cx: &mut App) {
        self.request_address(cx);
    }

    /// Keyboard activation of the command bar (`OnCommandBarRequested`).
    fn request_command_bar(&self, _cx: &mut App) {}

    /// Click on the site-security button inside the address bar.
    fn request_security_menu(&self, _cx: &mut App) {}

    /// Whether the host rounds the page's top and bottom corners apart, which
    /// a toolbar that joins the page needs.
    fn supports_content_radii(&self) -> bool {
        false
    }

    /// Whether the host delivers versioned suggestion snapshots (`abi.h`).
    fn supports_suggestion_snapshots(&self) -> bool {
        false
    }

    /// Returns keyboard focus to the active web page (`shell.cpp:376`,
    /// `command_bar.cpp:447`).
    fn focus_page(&self, _cx: &mut App) {}

    /// Queries autocomplete suggestions for `request` and `text`.
    fn query_suggestions(&self, _request: NonZeroU32, _text: &str, _cx: &mut App) {}

    /// Cancels an in-flight autocomplete query (`AddressEffects::cancel_suggestions`).
    fn cancel_suggestions(&self, _request: NonZeroU32, _cx: &mut App) {}

    /// Accepts a non-snapshot autocomplete suggestion row (`abi.h`).
    fn accept_suggestion(
        &self,
        _request: Option<NonZeroU32>,
        _index: usize,
        _disposition: Disposition,
        _cx: &mut App,
    ) {
    }

    /// Accepts a versioned snapshot suggestion row (`abi.h`).
    fn accept_suggestion_snapshot(
        &self,
        _request: NonZeroU32,
        _generation: u64,
        _index: usize,
        _disposition: Disposition,
        _cx: &mut App,
    ) {
    }

    /// Synchronizes host highlight selection for a suggestion snapshot.
    fn select_suggestion_snapshot(
        &self,
        _request: NonZeroU32,
        _generation: u64,
        _index: usize,
        _cx: &mut App,
    ) {
    }

    /// Deletes a deletable suggestion snapshot row (`Shift+Delete` / row remove).
    fn delete_suggestion(
        &self,
        _request: NonZeroU32,
        _generation: u64,
        _index: usize,
        _cx: &mut App,
    ) {
    }

    /// Publishes address editor open/focus/text/selection state back to the browser.
    fn notify_address_state(
        &self,
        _flags: Flags<AddressFlag>,
        _request: Option<NonZeroU32>,
        _text: &str,
        _selection: AddressSelection,
        _edit_revision: u64,
        _cx: &mut App,
    ) {
    }

    /// Whether the browser can turn speech into address text.
    fn can_dictate(&self) -> bool {
        false
    }

    /// Starts listening for `request`. Text arrives through
    /// [`crate::ShellSession::set_dictation`].
    fn start_dictation(&self, _request: NonZeroU32, _cx: &mut App) {}

    /// Stops listening for `request`.
    fn stop_dictation(&self, _request: NonZeroU32, _cx: &mut App) {}

    /// Invokes a toolbar/address action (such as the dictation microphone).
    fn invoke_action(&self, _action: ActionId, _bounds: Rect, _cx: &mut App) {}

    /// Whether the browser accepts extension reordering; drags start only then.
    fn can_move_extension_action(&self) -> bool {
        false
    }

    /// Requests authoritative extension order from the browser after a drop.
    fn move_extension_action(
        &self,
        _action: ActionId,
        _pinned: bool,
        _index: usize,
        _cx: &mut App,
    ) {
    }

    /// Sends an operation on a download to the browser.
    fn download_command(&self, _id: DownloadId, _command: DownloadCommand, _cx: &mut App) {}

    /// Sends an operation on a playback or capture session to the browser.
    fn media_command(&self, _id: MediaId, _command: MediaCommand, _cx: &mut App) {}

    /// Seeks a playback session to a validated time in seconds.
    fn media_seek(&self, _id: MediaId, _seconds: f64, _cx: &mut App) {}

    /// Forwards an address navigation/editing key to the host handler (`OnAddressKey`).
    /// Returns `true` when the browser handled the key.
    fn forward_address_key(
        &self,
        _key: AddressKey,
        _modifiers: Flags<AddressModifier>,
        _cx: &mut App,
    ) -> bool {
        false
    }

    /// Dragged sidebar width in DIPs (`OnSidebarResized`).
    fn resize_sidebar(&self, _width: f32, _cx: &mut App) {}

    /// Sidebar mode toggle (`Cycle`, `Collapse`, `Compact`).
    fn toggle_sidebar(&self, _toggle: SidebarToggle, _cx: &mut App) {}

    /// Whether the host supports switching workspaces (`switch_space`).
    fn can_switch_space(&self) -> bool {
        true
    }

    /// Selects a workspace from the sidebar footer switcher or workspace swipe.
    fn select_space(&self, _space: SpaceId, _cx: &mut App) {}

    /// Reorders a workspace in the Library Spaces view (`abi.h:2801`).
    fn move_space(&self, _space: SpaceId, _to_index: usize, _cx: &mut App) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "move_space unsupported"))
    }

    /// Moves a background tab to another workspace (`abi.h:2802-2803`).
    fn move_space_tab(
        &self,
        _tab: TabId,
        _space: SpaceId,
        _to_index: usize,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "move_space_tab unsupported",
        ))
    }

    /// Opens the workspace switcher or space context menu.
    fn request_space_menu(&self, _space: Option<SpaceId>, _cx: &mut App) {}

    /// Asks the browser to publish the current rename text and open the tab editor.
    fn request_tab_rename(&self, _tab: TabId, _cx: &mut App) {}

    /// Submits the edited tab title to its browser model.
    fn rename_tab(&self, _tab: TabId, _title: &str, _cx: &mut App) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "tab rename unsupported"))
    }

    /// Whether the host supports folder commands (`abi.h:2653`).
    fn can_folders(&self) -> bool {
        false
    }

    /// Submits a folder create/rename/collapse/move/move-tab command (`abi.h:2653-2654`).
    fn folder_command(&self, _command: &FolderCommand<'_>, _cx: &mut App) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "folder_command unsupported",
        ))
    }

    /// Queries host multi-page capabilities (`abi.h:2646`).
    fn multi_page_capabilities(&self) -> MultiPageCapabilities {
        MultiPageCapabilities::default()
    }

    /// Submits a multi-page split or Glance command (`abi.h:2647-2648`).
    fn multi_page_command(&self, _command: &MultiPageCommand, _cx: &mut App) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "multi_page_command unsupported",
        ))
    }

    /// Offers a tab dragged from the tab list to the page. Returns whether the
    /// tab can join it, or for a drop whether it does.
    fn drag_tab_over_page(&self, _drag: &TabPageDrag, _cx: &mut App) -> bool {
        false
    }

    /// Whether the host can persist the first-use Glance choice.
    fn can_answer_glance_prompt(&self) -> bool {
        false
    }

    /// Keeps Glance enabled or turns it off after the first-use prompt.
    fn answer_glance_prompt(&self, _keep: bool, _cx: &mut App) {}

    /// Toggles the Library panel (`OnLibraryToggled`).
    fn toggle_library(&self, _cx: &mut App) {}

    /// Optional Library operations the browser implements.
    fn library_capabilities(&self) -> LibraryCapabilities {
        LibraryCapabilities::default()
    }

    /// Starts or stops publishing one Library section.
    fn library_visibility_changed(&self, _section: LibrarySection, _visible: bool, _cx: &mut App) {}

    /// Runs a validated Library row or section command.
    fn library_command(
        &self,
        _section: LibrarySection,
        _item: Option<LibraryItemId>,
        _command: LibraryCommand,
        _cx: &mut App,
    ) {
    }

    /// Replaces the browser's history query. `false` means it was rejected.
    fn set_library_history_query(&self, _query: &LibraryHistoryQuery, _cx: &mut App) -> bool {
        false
    }

    /// Asks for the next page of the current query.
    fn load_more_library_history(&self, _generation: u64, _cx: &mut App) -> bool {
        false
    }

    /// Switches one Boost on or off.
    fn set_library_item_enabled(
        &self,
        _section: LibrarySection,
        _item: LibraryItemId,
        _enabled: bool,
        _cx: &mut App,
    ) -> bool {
        false
    }

    /// Saves a routing rule. `false` keeps the form open with an error.
    fn save_routing_rule(&self, _draft: &RoutingDraft, _cx: &mut App) -> bool {
        false
    }

    /// Says which files the open Media section shows, how large, and where the
    /// preview's video plays.
    fn set_library_media_view(&self, _view: &LibraryMediaView, _cx: &mut App) {}

    /// Refreshes the Library download list on window activation (`WindowUpdate::refresh_downloads`).
    fn refresh_downloads(&self, _cx: &mut App) {}

    /// Opens the sidebar Create menu (`New Space` / `New Folder`).
    fn request_create_menu(&self, _cx: &mut App) {}

    /// Opens the browser application menu (`MenuKind::App`).
    fn request_app_menu(&self, _cx: &mut App) {}

    /// Requests a native menu snapshot from the browser (`MenuUpdate::request`).
    fn request_menu(&self, _request: MenuRequest, _cx: &mut App) {}

    /// Executes a command selected from the active menu (`request_id`, `command_id`).
    fn menu_command(&self, _id: NonZeroU32, _command_id: i32, _cx: &mut App) {}

    /// Notifies the browser that a menu interaction closed (`MenuUpdate::closed`).
    fn menu_closed(&self, _id: NonZeroU32, _cx: &mut App) {}

    /// Sends a caption window command (`Minimize`, `ToggleMaximize`, `Close`).
    fn window_command(&self, _command: WindowCommand, _cx: &mut App) {}

    /// Whether the host accepts workspace appearance transactions.
    fn can_edit_workspace_theme(&self) -> bool {
        false
    }

    /// Publishes a preview or confirms one workspace appearance.
    fn edit_workspace_theme(
        &self,
        _space: Option<SpaceId>,
        _theme: &kr_core::model::workspace_theme::WorkspaceTheme,
        _commit: bool,
        _cx: &mut App,
    ) {
    }

    /// Whether the host accepts page styling transactions.
    fn can_edit_boost(&self) -> bool {
        false
    }

    /// Applies one operation to the matching live browser draft.
    fn edit_boost(
        &self,
        _kind: kr_core::model::boost::BoostEdit,
        _draft: &kr_core::model::boost::BoostDraft,
        _cx: &mut App,
    ) -> bool {
        false
    }

    /// Whether the host supports creating/editing/deleting workspaces (`abi.h`).
    fn can_edit_workspaces(&self) -> bool {
        false
    }

    /// Submits a workspace upsert or deletion (`workspace_controller.cpp:218`).
    fn edit_workspace(&self, _kind: WorkspaceEditKind, _space: &Space, _cx: &mut App) {}

    /// Whether the host supports draft-based inline sidebar workspace creation.
    fn can_draft_space(&self) -> bool {
        false
    }

    /// Begins a host draft workspace (`space_creation_controller.cpp:13-23`).
    fn begin_space_draft(&self, _request: NonZeroU64, _seed: &Space, _cx: &mut App) -> bool {
        false
    }

    /// Commits or discards an active draft workspace (`space_creation_controller.cpp:25-28`).
    fn finish_space_draft(&self, _space: SpaceId, _commit: bool, _cx: &mut App) -> bool {
        false
    }

    /// Whether the host supports assigning or creating per-Space profiles.
    fn can_set_space_profiles(&self) -> bool {
        false
    }

    /// Creates a new workspace with an existing or new profile (`workspace_controller.cpp:260`).
    fn create_space(
        &self,
        _space: &Space,
        _profile: Option<ProfileId>,
        _new_profile: &str,
        _cx: &mut App,
    ) {
    }

    /// Assigns an existing or new profile to a workspace (`workspace_controller.cpp:264`).
    fn set_space_profile(
        &self,
        _space: SpaceId,
        _profile: Option<ProfileId>,
        _new_profile: &str,
        _cx: &mut App,
    ) {
    }

    /// Whether the host supports custom tab icons (`ShowTabIconEditor`).
    fn can_set_tab_icon(&self) -> bool {
        false
    }

    /// Updates or resets (`""`) a pinned/tab icon (`workspace_controller.cpp:196`).
    fn set_tab_icon(&self, _tab: TabId, _glyph: &str, _cx: &mut App) {}

    /// Opens the theme editor for a draft workspace during Space creation.
    fn request_space_creation_theme(&self, _space: SpaceId, _cx: &mut App) {}

    /// Requests the container catalog for `profile`.
    fn request_container_catalog(&self, _profile: ProfileId, _cx: &mut App) {}

    /// Requests the current default container for `space`.
    fn request_default_container(&self, _space: SpaceId, _cx: &mut App) {}

    /// Sets or clears a workspace's default container (`containers_controller.cpp`).
    fn set_space_default_container(
        &self,
        _space: SpaceId,
        _profile: ProfileId,
        _container: &str,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "set_space_default_container unsupported",
        ))
    }

    /// Whether the host handles site permission prompt responses.
    fn can_respond_to_permission_prompt(&self) -> bool {
        false
    }

    /// Delivers the user's decision for an active permission prompt (`browser_tools_controller.cpp:251`).
    fn respond_to_permission_prompt(
        &self,
        _request: u64,
        _decision: PermissionDecision,
        _cx: &mut App,
    ) {
    }

    /// Requests passive hover preview data for `tab` (`abi.h:2535`).
    fn request_tab_preview(&self, _request_id: u32, _tab: TabId, _cx: &mut App) {}

    /// Cancels an active tab hover preview request (`abi.h:2536`).
    fn cancel_tab_preview(&self, _request_id: u32, _cx: &mut App) {}

    /// Asks for a mail tab's inbox. The browser replies through
    /// [`crate::ShellSession::set_inbox_preview`] until the request is cancelled.
    fn request_inbox_preview(&self, _request: NonZeroU32, _tab: TabId, _cx: &mut App) {}

    /// Ends an inbox request.
    fn cancel_inbox_preview(&self, _request: NonZeroU32, _cx: &mut App) {}

    /// Runs a command on a tab's inbox.
    fn run_inbox_command(&self, _tab: TabId, _command: &InboxCommand, _cx: &mut App) {}

    /// Requests thumbnails for one visible page of the Ctrl+Tab switcher (`abi.h:2667`).
    fn request_tab_switcher_previews(&self, _request_id: u32, _tabs: &[TabId], _cx: &mut App) {}

    /// Cancels an active Ctrl+Tab switcher preview request (`abi.h:2671`).
    fn cancel_tab_switcher_previews(&self, _request_id: u32, _cx: &mut App) {}

    /// Notifies the host when the Task Manager window opens or hides (`abi.h:2576`).
    fn task_manager_visibility_changed(&self, _visible: bool, _cx: &mut App) {}

    /// Activates the tab or window owning `task`.
    fn activate_task(&self, _task: TaskId, _cx: &mut App) {}

    /// Requests terminating the selected browser tasks.
    fn end_tasks(&self, _tasks: &[TaskId], _cx: &mut App) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "end_tasks unsupported"))
    }

    /// Whether the browser can open its Site settings page.
    fn can_open_site_settings(&self) -> bool {
        false
    }

    /// Opens the browser's Site settings page for `origin`, or for all sites
    /// when it's empty.
    fn open_site_settings(&self, _origin: &str, _cx: &mut App) {}

    /// Whether a quick window can be promoted to a full main window.
    fn can_promote_quick_window(&self) -> bool {
        false
    }

    /// Promotes the quick window into a full browser window (`shell.cpp:581`).
    fn promote_quick_window(&self, _cx: &mut App) {}

    /// Whether quick window intro/download notice cards can be dismissed.
    fn can_dismiss_quick_window_notice(&self) -> bool {
        false
    }

    /// Dismisses the quick window intro (`None`) or download notice (`Some(id)`).
    fn dismiss_quick_window_notice(&self, _download: Option<DownloadId>, _cx: &mut App) {}

    /// Whether appearance preferences can be edited by Settings.
    fn can_edit_appearance(&self) -> bool {
        false
    }

    /// Whether layout preferences can be edited by Settings.
    fn can_edit_layout(&self) -> bool {
        false
    }

    /// Whether browser-owned settings can be edited by Settings.
    fn can_edit_settings(&self) -> bool {
        false
    }

    /// Whether Settings browser actions can be invoked.
    fn can_invoke_settings(&self) -> bool {
        false
    }

    /// Whether the default-browser action is available.
    fn can_set_default_browser(&self) -> bool {
        false
    }

    /// Whether the default search engine can be changed.
    fn can_choose_search(&self) -> bool {
        false
    }

    /// Whether keyboard shortcut editing is available.
    fn can_edit_shortcuts(&self) -> bool {
        false
    }

    /// Whether middle-click sleep on pinned tabs is supported.
    fn can_sleep_tabs(&self) -> bool {
        false
    }

    /// Reports controls that moved, appeared or left, so the browser's own
    /// popups open against them.
    fn set_anchors(&self, _anchors: Vec<Anchor>, _cx: &mut App) {}

    /// Unloads a tab and keeps it in the list.
    fn sleep_tab(&self, _tab: TabId, _cx: &mut App) {}

    /// Whether a pinned tab can return to the page it was pinned on.
    fn can_reset_pinned_tabs(&self) -> bool {
        false
    }

    /// Returns a pinned tab to the page it was pinned on.
    fn reset_pinned_tab(&self, _tab: TabId, _cx: &mut App) {}

    /// Whether a new tab can open in a chosen container.
    fn can_open_container_tab(&self) -> bool {
        false
    }

    /// Opens a blank foreground tab in the chosen container.
    fn new_tab_in_container(&self, _choice: &ContainerChoice, _cx: &mut App) {}

    /// Whether an address can open in a chosen container.
    fn can_choose_container(&self) -> bool {
        false
    }

    /// Names the container of the tab that the next submitted address opens. On
    /// an error, that address must not open.
    fn choose_container(&self, _choice: &ContainerChoice, _cx: &mut App) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "choose_container unsupported",
        ))
    }

    /// Publishes updated layout preferences from Settings.
    fn set_layout_prefs(&self, _prefs: kr_core::model::layout::LayoutPrefs, _cx: &mut App) {}

    /// Publishes updated appearance preferences and optional interface font family.
    fn set_appearance_prefs(
        &self,
        _prefs: kr_core::model::appearance::AppearancePrefs,
        _interface_font: Option<&str>,
        _cx: &mut App,
    ) {
    }

    /// Whether the browser stores a look for the profile.
    fn can_edit_look(&self) -> bool {
        false
    }

    /// Reports what the user did in one of the browser's dialogs.
    fn dialog_action(
        &self,
        _dialog: kr_core::core::ids::DialogId,
        _action: kr_core::model::browser_dialog::DialogAction,
        _cx: &mut App,
    ) {
    }

    /// Reports what the user did in the bar that searches the page.
    fn find_action(&self, _action: kr_core::model::find_bar::FindAction, _cx: &mut App) {}

    /// Gives the browser the interface's dialog look, for its own dialogs.
    fn dialog_style_changed(
        &self,
        _style: &kr_core::model::dialog_style::DialogStyle,
        _cx: &mut App,
    ) {
    }

    /// Stores the chosen look and the user's own themes, then publishes them
    /// to each of the profile's windows.
    fn set_interface_theme(
        &self,
        _look: kr_core::model::look::InterfaceLook,
        _themes: &str,
        _cx: &mut App,
    ) {
    }

    /// Notifies the host when Settings visibility changes.
    fn settings_visibility_changed(
        &self,
        _section: kr_core::model::settings::SettingsSection,
        _visible: bool,
        _cx: &mut App,
    ) {
    }

    /// Submits a browser-owned setting edit request.
    fn edit_browser_setting(
        &self,
        _request: NonZeroU64,
        _setting: kr_core::model::browser_settings::BrowserSetting,
        _value: u32,
        _cx: &mut App,
    ) {
    }

    /// Invokes a Settings action button or browser page link.
    fn invoke_settings_action(
        &self,
        _request: NonZeroU64,
        _action: kr_core::model::browser_settings::SettingsAction,
        _cx: &mut App,
    ) {
    }

    /// Requests making Krypton the default browser.
    fn request_default_browser(&self, _request: NonZeroU64, _cx: &mut App) {}

    /// Sets the default search engine.
    fn set_default_search_engine(&self, _engine: SearchEngineId, _cx: &mut App) {}

    /// Whether the browser records the end of first-run setup.
    fn can_onboard(&self) -> bool {
        false
    }

    /// Whether the browser can import from another browser profile.
    fn can_import(&self) -> bool {
        false
    }

    /// Setup covers the window, or has left it.
    fn onboarding_visibility_changed(&self, _visible: bool, _cx: &mut App) {}

    /// Starts copying `items` from `source`.
    fn start_import(
        &self,
        _source: ImportSourceId,
        _items: Flags<ImportData>,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "import unsupported"))
    }

    /// Asks to become the default browser, and says whether the request began.
    fn ask_default_browser(&self, _cx: &mut App) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "default browser unsupported",
        ))
    }

    /// Makes `engine` the default, and says whether the browser accepted it.
    fn choose_search_engine(&self, _engine: SearchEngineId, _cx: &mut App) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "search unsupported"))
    }

    /// Setup ended on `last_step`.
    fn onboarding_finished(
        &self,
        _outcome: OnboardingOutcome,
        _last_step: OnboardingStep,
        _cx: &mut App,
    ) {
    }

    /// Whether optional privacy features can be edited.
    fn can_edit_privacy_features(&self) -> bool {
        false
    }

    /// Whether the browser supports relaunching from Settings.
    fn can_relaunch_browser(&self) -> bool {
        false
    }

    /// Notifies the host when the optional privacy features surface shows or hides.
    fn privacy_features_visibility_changed(&self, _visible: bool, _cx: &mut App) {}

    /// Requests enabling or disabling an optional privacy feature.
    fn set_privacy_feature(
        &self,
        _id: kr_core::core::ids::PrivacyFeatureId,
        _enabled: bool,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "set_privacy_feature unsupported",
        ))
    }

    /// Requests a browser relaunch to apply pending privacy changes.
    fn relaunch_browser(&self, _cx: &mut App) {}

    /// Requests the current keyboard shortcut catalog from the host.
    fn request_shortcuts(&self, _cx: &mut App) {}

    /// Assigns a new shortcut chord for `command`.
    fn set_shortcut(
        &self,
        _command: u32,
        _chord: kr_core::model::settings::ShortcutChord,
        _replace_conflict: u32,
        _cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        kr_core::model::settings::ShortcutResult::Rejected
    }

    /// Removes the assigned shortcut binding for `command`.
    fn unassign_shortcut(
        &self,
        _command: u32,
        _cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        kr_core::model::settings::ShortcutResult::Rejected
    }

    /// Resets `command` (or all commands when `0`) to its default shortcut.
    fn reset_shortcut(
        &self,
        _command: u32,
        _cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        kr_core::model::settings::ShortcutResult::Rejected
    }

    /// Suspends or resumes host shortcut dispatch during key capture.
    fn suspend_shortcuts(&self, _suspended: bool, _cx: &mut App) {}

    /// Whether the host supports container CRUD and reordering.
    fn can_edit_containers(&self) -> bool {
        false
    }

    /// Applies a container create, update, remove, or move request.
    fn edit_container(
        &self,
        _profile: ProfileId,
        _kind: kr_core::model::containers::ContainerEdit,
        _container: &kr_core::model::containers::Container,
        _index: usize,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "edit_container unsupported",
        ))
    }

    /// Whether the host supports managing local translation/voice models.
    fn can_manage_local_models(&self) -> bool {
        false
    }

    /// Sends a download, remove, or select command for a local model.
    fn manage_local_model(
        &self,
        _kind: kr_core::model::local_models::LocalModelKind,
        _id: u32,
        _command: kr_core::model::local_models::LocalModelCommand,
        _cx: &mut App,
    ) -> CoreResult {
        Err(Error::new(
            ErrorCode::Unsupported,
            "manage_local_model unsupported",
        ))
    }

    /// Whether the browser reports sync and takes requests for it.
    fn can_sync(&self) -> bool {
        false
    }

    /// Tells the browser when something starts or stops showing sync. It
    /// reports the state only while something does.
    fn sync_visibility_changed(&self, _visible: bool, _cx: &mut App) {}

    /// Passes on what the user asked for. The outcome arrives as a new state.
    fn sync_action(&self, _action: &kr_core::model::sync::SyncAction, _cx: &mut App) -> CoreResult {
        Err(Error::new(ErrorCode::Unsupported, "sync unsupported"))
    }
}

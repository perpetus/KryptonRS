//! Optional host callbacks copied from the versioned browser table.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks on the host UI thread"
)]

#[cfg(feature = "embed-shell")]
mod anchors;
#[cfg(feature = "embed-shell")]
mod chrome_actions;
mod containers;
#[cfg(feature = "embed-shell")]
mod dictation;
#[cfg(feature = "embed-shell")]
mod editors;
#[cfg(feature = "embed-shell")]
mod inbox;
mod library;
mod local_models;
#[cfg(feature = "embed-shell")]
mod onboarding;
mod privacy;
#[cfg(feature = "embed-shell")]
mod quick_window;
mod settings_calls;
mod shortcuts;
#[cfg(feature = "embed-shell")]
mod tabs;

use std::{ffi::c_void, mem::size_of, num::NonZeroU32, ptr::null};

use gpui::App;
use kr_abi_types::{
    KrActionId, KrAddressState, KrBrowser, KrFolderCommand, KrLayoutPrefs,
    KrMultiPageCapability_KR_MULTI_PAGE_COMPLETE, KrMultiPageCapability_KR_MULTI_PAGE_GLANCE,
    KrMultiPageCapability_KR_MULTI_PAGE_SNAP_LAYOUTS, KrMultiPageCapability_KR_MULTI_PAGE_SPLITS,
    KrMultiPageCommand, KrRect, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT,
    KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellMetrics, KrStr,
};
#[cfg(feature = "embed-shell")]
use kr_abi_types::{KrColor, KrWindowBackdrop, KrWorkspaceTheme};
use kr_core::{
    core::{
        flags::Flags,
        geometry::Rect,
        ids::{ActionId, FolderId, SpaceId, TabId},
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::{
        address::{AddressFlag, AddressSelection},
        folder::FolderCommand,
        layout::LayoutPrefs,
        menu::MenuKind,
        navigation::{Disposition, NavCommand},
        tabs::TabFlag,
        window::WindowCommand,
    },
    state::store::{AddressStateSnapshot, MenuRequest},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::{host_call, host_call_without_app},
};

type VoidCallback = unsafe extern "C" fn(*mut c_void);
type TabCallback = unsafe extern "C" fn(*mut c_void, u64);
type MoveTab = unsafe extern "C" fn(*mut c_void, u64, u64, usize);
type SetTabFlags = unsafe extern "C" fn(*mut c_void, u64, u32, u32);
type SpaceCallback = unsafe extern "C" fn(*mut c_void, u64);
type Navigate = unsafe extern "C" fn(*mut c_void, KrStr, u32);
type CommandU32 = unsafe extern "C" fn(*mut c_void, u32);
type QuerySuggestions = unsafe extern "C" fn(*mut c_void, u32, KrStr);
type AcceptSuggestion = unsafe extern "C" fn(*mut c_void, u32, usize, u32);
type InvokeAction = unsafe extern "C" fn(*mut c_void, KrActionId, KrRect);
type RequestMenu = unsafe extern "C" fn(*mut c_void, u32, u32, u64, KrRect);
type MenuCommand = unsafe extern "C" fn(*mut c_void, u32, i32);
type SetContentBounds = unsafe extern "C" fn(*mut c_void, KrRect, f32);
type SetContentBoundsWithRadii = unsafe extern "C" fn(*mut c_void, KrRect, f32, f32);
type SetDragRegions = unsafe extern "C" fn(*mut c_void, *const KrRect, usize);
type SetShellMetrics = unsafe extern "C" fn(*mut c_void, *const KrShellMetrics);
type SetLayoutPrefs = unsafe extern "C" fn(*mut c_void, *const KrLayoutPrefs);
type AddressStateChanged = unsafe extern "C" fn(*mut c_void, *const KrAddressState);
type AcceptSuggestionSnapshot = unsafe extern "C" fn(*mut c_void, u32, u64, usize, u32);
type SelectSuggestionSnapshot = unsafe extern "C" fn(*mut c_void, u32, u64, usize);
type DeleteSuggestionSnapshot = unsafe extern "C" fn(*mut c_void, u32, u64, usize);
type HandleAddressKey = unsafe extern "C" fn(*mut c_void, u32, u32) -> bool;
type UnhandledKey = unsafe extern "C" fn(*mut c_void, *const c_void) -> bool;
type MultiPageCapabilitiesFn = unsafe extern "C" fn(*mut c_void) -> u32;
type MultiPageCommandFn = unsafe extern "C" fn(*mut c_void, *const KrMultiPageCommand) -> KrResult;
type FolderCommandFn = unsafe extern "C" fn(*mut c_void, *const KrFolderCommand) -> KrResult;
type RefreshDownloads = unsafe extern "C" fn(*mut c_void);
type MoveSpace = unsafe extern "C" fn(*mut c_void, u64, usize) -> KrResult;
type MoveSpaceTab = unsafe extern "C" fn(*mut c_void, u64, u64, usize) -> KrResult;
#[cfg(feature = "embed-shell")]
type RequestTabPreview = unsafe extern "C" fn(*mut c_void, u32, u64);
#[cfg(feature = "embed-shell")]
type CancelTabPreview = unsafe extern "C" fn(*mut c_void, u32);
#[cfg(feature = "embed-shell")]
type RequestTabSwitcherPreviews = unsafe extern "C" fn(*mut c_void, u32, *const u64, usize);
#[cfg(feature = "embed-shell")]
type CancelTabSwitcherPreviews = unsafe extern "C" fn(*mut c_void, u32);
#[cfg(feature = "embed-shell")]
type TaskManagerVisibilityChanged = unsafe extern "C" fn(*mut c_void, bool);
#[cfg(feature = "embed-shell")]
type ActivateTask = unsafe extern "C" fn(*mut c_void, u64);
#[cfg(feature = "embed-shell")]
type EndTasks = unsafe extern "C" fn(*mut c_void, *const u64, usize) -> KrResult;
#[cfg(feature = "embed-shell")]
type SitePermissionsVisibilityChanged = unsafe extern "C" fn(*mut c_void, KrStr, bool);
#[cfg(feature = "embed-shell")]
type SetSitePermission = unsafe extern "C" fn(*mut c_void, u64, u32) -> KrResult;
#[cfg(feature = "embed-shell")]
type ResetSitePermissions = unsafe extern "C" fn(*mut c_void, KrStr) -> KrResult;
#[cfg(feature = "embed-shell")]
type PermissionPromptResponse = unsafe extern "C" fn(*mut c_void, u64, u32);
#[cfg(feature = "embed-shell")]
type SetWindowBackground = unsafe extern "C" fn(*mut c_void, KrColor, KrColor);
#[cfg(feature = "embed-shell")]
type SetWindowTheme = unsafe extern "C" fn(*mut c_void, *const KrWorkspaceTheme, bool);
#[cfg(feature = "embed-shell")]
type SetWindowBackdrop = unsafe extern "C" fn(*mut c_void, *const KrWindowBackdrop);

/// Owned copy of [`AddressStateSnapshot`] so callers drop any [`Store`] borrow before calling out.
pub(super) struct OwnedAddressState {
    flags: u32,
    request_id: u32,
    text: String,
    selection: AddressSelection,
    edit_revision: u64,
}

impl OwnedAddressState {
    pub(super) fn from_snapshot(snapshot: AddressStateSnapshot<'_>) -> Self {
        Self::from_parts(
            snapshot.flags,
            snapshot.request_id,
            snapshot.text.to_owned(),
            snapshot.selection,
            snapshot.edit_revision,
        )
    }

    pub(super) fn from_parts(
        flags: Flags<AddressFlag>,
        request_id: Option<NonZeroU32>,
        text: String,
        selection: AddressSelection,
        edit_revision: u64,
    ) -> Self {
        Self {
            flags: flags.bits(),
            request_id: request_id.map_or(0, NonZeroU32::get),
            text,
            selection,
            edit_revision,
        }
    }
}

pub(super) struct BrowserCallbacks {
    context: *mut c_void,
    #[cfg(feature = "embed-shell")]
    chrome_actions: chrome_actions::ChromeActions,
    #[cfg(feature = "embed-shell")]
    editors: editors::EditorCallbacks,
    activate_tab: Option<TabCallback>,
    close_tab: Option<TabCallback>,
    new_tab: Option<VoidCallback>,
    move_tab: Option<MoveTab>,
    set_tab_flags: Option<SetTabFlags>,
    switch_space: Option<SpaceCallback>,
    navigate: Option<Navigate>,
    nav_command: Option<CommandU32>,
    query_suggestions: Option<QuerySuggestions>,
    accept_suggestion: Option<AcceptSuggestion>,
    invoke_action: Option<InvokeAction>,
    request_menu: Option<RequestMenu>,
    menu_command: Option<MenuCommand>,
    close_menu: Option<CommandU32>,
    window_command: Option<CommandU32>,
    set_content_bounds: Option<SetContentBounds>,
    set_content_bounds_with_radii: Option<SetContentBoundsWithRadii>,
    #[expect(
        dead_code,
        reason = "Win32 owns frame hit testing (shell.cpp:1237, shell_view.cpp:1219); ABI slot stays preserved"
    )]
    set_drag_regions: Option<SetDragRegions>,
    set_shell_metrics: Option<SetShellMetrics>,
    #[cfg(feature = "embed-shell")]
    set_window_background: Option<SetWindowBackground>,
    #[cfg(feature = "embed-shell")]
    set_window_theme: Option<SetWindowTheme>,
    #[cfg(feature = "embed-shell")]
    set_window_backdrop: Option<SetWindowBackdrop>,
    set_layout_prefs: Option<SetLayoutPrefs>,
    focus_page: Option<VoidCallback>,
    address_state_changed: Option<AddressStateChanged>,
    cancel_suggestions: Option<CommandU32>,
    accept_suggestion_snapshot: Option<AcceptSuggestionSnapshot>,
    select_suggestion_snapshot: Option<SelectSuggestionSnapshot>,
    delete_suggestion_snapshot: Option<DeleteSuggestionSnapshot>,
    handle_address_key: Option<HandleAddressKey>,
    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(dead_code, reason = "GAP 9 key forwarding is wired under embed-shell")
    )]
    unhandled_key: Option<UnhandledKey>,
    multi_page_capabilities_bits: u32,
    multi_page_command: Option<MultiPageCommandFn>,
    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(dead_code, reason = "Used by the embedded Glance prompt")
    )]
    answer_glance_prompt: Option<unsafe extern "C" fn(*mut c_void, bool)>,
    folder_command: Option<FolderCommandFn>,
    #[cfg(feature = "embed-shell")]
    rename_tab: Option<unsafe extern "C" fn(*mut c_void, u64, KrStr) -> KrResult>,
    #[cfg(feature = "embed-shell")]
    request_tab_rename: Option<TabCallback>,
    refresh_downloads: Option<RefreshDownloads>,
    move_space: Option<MoveSpace>,
    move_space_tab: Option<MoveSpaceTab>,
    #[cfg(feature = "embed-shell")]
    request_tab_preview: Option<RequestTabPreview>,
    #[cfg(feature = "embed-shell")]
    cancel_tab_preview: Option<CancelTabPreview>,
    #[cfg(feature = "embed-shell")]
    request_tab_switcher_previews: Option<RequestTabSwitcherPreviews>,
    #[cfg(feature = "embed-shell")]
    cancel_tab_switcher_previews: Option<CancelTabSwitcherPreviews>,
    #[cfg(feature = "embed-shell")]
    task_manager_visibility_changed: Option<TaskManagerVisibilityChanged>,
    #[cfg(feature = "embed-shell")]
    activate_task: Option<ActivateTask>,
    #[cfg(feature = "embed-shell")]
    end_tasks: Option<EndTasks>,
    #[cfg(feature = "embed-shell")]
    site_permissions_visibility_changed: Option<SitePermissionsVisibilityChanged>,
    #[cfg(feature = "embed-shell")]
    set_site_permission: Option<SetSitePermission>,
    #[cfg(feature = "embed-shell")]
    reset_site_permissions: Option<ResetSitePermissions>,
    #[cfg(feature = "embed-shell")]
    permission_prompt_response: Option<PermissionPromptResponse>,
    settings_calls: settings_calls::SettingsCallbacks,
    privacy: privacy::PrivacyCalls,
    shortcuts: shortcuts::ShortcutCalls,
    containers: containers::ContainerCalls,
    #[cfg(feature = "embed-shell")]
    inbox: inbox::InboxCalls,
    #[cfg(feature = "embed-shell")]
    quick_window: quick_window::QuickWindowCalls,
    #[cfg(feature = "embed-shell")]
    dictation: dictation::DictationCalls,
    #[cfg(feature = "embed-shell")]
    onboarding: onboarding::OnboardingCalls,
    #[cfg(feature = "embed-shell")]
    anchors: anchors::AnchorCalls,
    #[cfg(feature = "embed-shell")]
    tabs: tabs::TabCalls,
    library: library::LibraryCalls,
    local_models: local_models::LocalModelCalls,
    can_edit_appearance: bool,
    can_edit_layout: bool,
}

pub(super) fn borrow_str(text: &str) -> KrStr {
    KrStr {
        data: if text.is_empty() {
            null()
        } else {
            text.as_ptr().cast()
        },
        size: text.len(),
    }
}

fn map_kr_result(code: KrResult, unsupported: &'static str, rejected: &'static str) -> CoreResult {
    if code == KrResult_KR_OK {
        Ok(())
    } else if code == KrResult_KR_ERR_UNSUPPORTED {
        Err(Error::new(ErrorCode::Unsupported, unsupported))
    } else {
        Err(Error::new(ErrorCode::InvalidArgument, rejected))
    }
}

impl BrowserCallbacks {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Option<Self> {
        let context = field!(record, KrBrowser, self_)?;
        let multi_page_command = field!(record, KrBrowser, multi_page_command).flatten();
        let multi_page_capabilities: Option<MultiPageCapabilitiesFn> =
            field!(record, KrBrowser, multi_page_capabilities).flatten();
        let multi_page_capabilities_bits =
            if let (Some(_), Some(query)) = (multi_page_command, multi_page_capabilities) {
                host_call_without_app(|| {
                    // SAFETY: The host owns the table context during create.
                    unsafe { query(context) }
                })
            } else {
                0
            };

        Some(Self {
            context,
            activate_tab: field!(record, KrBrowser, activate_tab).flatten(),
            close_tab: field!(record, KrBrowser, close_tab).flatten(),
            new_tab: field!(record, KrBrowser, new_tab).flatten(),
            move_tab: field!(record, KrBrowser, move_tab).flatten(),
            set_tab_flags: field!(record, KrBrowser, set_tab_flags).flatten(),
            switch_space: field!(record, KrBrowser, switch_space).flatten(),
            navigate: field!(record, KrBrowser, navigate).flatten(),
            nav_command: field!(record, KrBrowser, nav_command).flatten(),
            query_suggestions: field!(record, KrBrowser, query_suggestions).flatten(),
            accept_suggestion: field!(record, KrBrowser, accept_suggestion).flatten(),
            invoke_action: field!(record, KrBrowser, invoke_action).flatten(),
            #[cfg(feature = "embed-shell")]
            chrome_actions: chrome_actions::ChromeActions::read(record),
            #[cfg(feature = "embed-shell")]
            editors: editors::EditorCallbacks::read(record),
            request_menu: field!(record, KrBrowser, request_menu).flatten(),
            menu_command: field!(record, KrBrowser, menu_command).flatten(),
            close_menu: field!(record, KrBrowser, menu_closed).flatten(),
            window_command: field!(record, KrBrowser, window_command).flatten(),
            set_content_bounds: field!(record, KrBrowser, set_content_bounds).flatten(),
            set_content_bounds_with_radii: field!(record, KrBrowser, set_content_bounds_with_radii)
                .flatten(),
            set_drag_regions: field!(record, KrBrowser, set_drag_regions).flatten(),
            set_shell_metrics: field!(record, KrBrowser, set_shell_metrics).flatten(),
            #[cfg(feature = "embed-shell")]
            set_window_background: field!(record, KrBrowser, set_window_background).flatten(),
            #[cfg(feature = "embed-shell")]
            set_window_theme: field!(record, KrBrowser, set_window_theme).flatten(),
            #[cfg(feature = "embed-shell")]
            set_window_backdrop: field!(record, KrBrowser, set_window_backdrop).flatten(),
            set_layout_prefs: field!(record, KrBrowser, set_layout_prefs).flatten(),
            focus_page: field!(record, KrBrowser, focus_page).flatten(),
            address_state_changed: field!(record, KrBrowser, address_state_changed).flatten(),
            cancel_suggestions: field!(record, KrBrowser, cancel_suggestions).flatten(),
            accept_suggestion_snapshot: field!(record, KrBrowser, accept_suggestion_snapshot)
                .flatten(),
            select_suggestion_snapshot: field!(record, KrBrowser, select_suggestion_snapshot)
                .flatten(),
            delete_suggestion_snapshot: field!(record, KrBrowser, delete_suggestion_snapshot)
                .flatten(),
            handle_address_key: field!(record, KrBrowser, handle_address_key).flatten(),
            unhandled_key: field!(record, KrBrowser, unhandled_key).flatten(),
            multi_page_capabilities_bits,
            multi_page_command,
            answer_glance_prompt: field!(record, KrBrowser, answer_glance_prompt).flatten(),
            folder_command: field!(record, KrBrowser, folder_command).flatten(),
            #[cfg(feature = "embed-shell")]
            rename_tab: field!(record, KrBrowser, rename_tab).flatten(),
            #[cfg(feature = "embed-shell")]
            request_tab_rename: field!(record, KrBrowser, request_tab_rename).flatten(),
            refresh_downloads: field!(record, KrBrowser, refresh_downloads).flatten(),
            move_space: field!(record, KrBrowser, move_space).flatten(),
            move_space_tab: field!(record, KrBrowser, move_space_tab).flatten(),
            #[cfg(feature = "embed-shell")]
            request_tab_preview: field!(record, KrBrowser, request_tab_preview).flatten(),
            #[cfg(feature = "embed-shell")]
            cancel_tab_preview: field!(record, KrBrowser, cancel_tab_preview).flatten(),
            #[cfg(feature = "embed-shell")]
            request_tab_switcher_previews: field!(record, KrBrowser, request_tab_switcher_previews)
                .flatten(),
            #[cfg(feature = "embed-shell")]
            cancel_tab_switcher_previews: field!(record, KrBrowser, cancel_tab_switcher_previews)
                .flatten(),
            #[cfg(feature = "embed-shell")]
            task_manager_visibility_changed: field!(
                record,
                KrBrowser,
                task_manager_visibility_changed
            )
            .flatten(),
            #[cfg(feature = "embed-shell")]
            activate_task: field!(record, KrBrowser, activate_task).flatten(),
            #[cfg(feature = "embed-shell")]
            end_tasks: field!(record, KrBrowser, end_tasks).flatten(),
            #[cfg(feature = "embed-shell")]
            site_permissions_visibility_changed: field!(
                record,
                KrBrowser,
                site_permissions_visibility_changed
            )
            .flatten(),
            #[cfg(feature = "embed-shell")]
            set_site_permission: field!(record, KrBrowser, set_site_permission).flatten(),
            #[cfg(feature = "embed-shell")]
            reset_site_permissions: field!(record, KrBrowser, reset_site_permissions).flatten(),
            #[cfg(feature = "embed-shell")]
            permission_prompt_response: field!(record, KrBrowser, permission_prompt_response)
                .flatten(),
            settings_calls: settings_calls::SettingsCallbacks {
                set_appearance_prefs: field!(record, KrBrowser, set_appearance_prefs).flatten(),
                settings_visibility_changed: field!(record, KrBrowser, settings_visibility_changed)
                    .flatten(),
                edit_setting: field!(record, KrBrowser, edit_setting).flatten(),
                invoke_settings_action: field!(record, KrBrowser, invoke_settings_action).flatten(),
                request_default_browser: field!(record, KrBrowser, request_default_browser)
                    .flatten(),
                set_default_search_engine: field!(record, KrBrowser, set_default_search_engine)
                    .flatten(),
            },
            privacy: privacy::PrivacyCalls::read(record),
            shortcuts: shortcuts::ShortcutCalls::read(record),
            containers: containers::ContainerCalls::read(record),
            #[cfg(feature = "embed-shell")]
            inbox: inbox::InboxCalls::read(record),
            #[cfg(feature = "embed-shell")]
            quick_window: quick_window::QuickWindowCalls::read(record),
            #[cfg(feature = "embed-shell")]
            dictation: dictation::DictationCalls::read(record),
            #[cfg(feature = "embed-shell")]
            onboarding: onboarding::OnboardingCalls::read(record),
            #[cfg(feature = "embed-shell")]
            anchors: anchors::AnchorCalls::read(record),
            #[cfg(feature = "embed-shell")]
            tabs: tabs::TabCalls::read(record),
            library: library::LibraryCalls::read(record),
            local_models: local_models::LocalModelCalls::read(record),
            can_edit_appearance: field!(record, KrBrowser, set_appearance_prefs)
                .flatten()
                .is_some(),
            can_edit_layout: field!(record, KrBrowser, set_layout_prefs)
                .flatten()
                .is_some(),
        })
    }

    pub(super) const fn can_edit_appearance(&self) -> bool {
        self.can_edit_appearance
    }

    pub(super) const fn can_edit_layout(&self) -> bool {
        self.can_edit_layout
    }

    pub(super) const fn can_edit_settings(&self) -> bool {
        self.settings_calls.edit_setting.is_some()
    }

    pub(super) const fn can_invoke_settings(&self) -> bool {
        self.settings_calls.invoke_settings_action.is_some()
    }

    pub(super) const fn can_set_default_browser(&self) -> bool {
        self.settings_calls.request_default_browser.is_some()
    }

    pub(super) const fn can_choose_search(&self) -> bool {
        self.settings_calls.set_default_search_engine.is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn set_appearance_prefs(
        &self,
        prefs: kr_core::model::appearance::AppearancePrefs,
        interface_font: Option<&str>,
        cx: &mut App,
    ) {
        self.settings_calls
            .set_appearance(self.context, prefs, interface_font, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn settings_visibility_changed(
        &self,
        section: kr_core::model::settings::SettingsSection,
        visible: bool,
        cx: &mut App,
    ) {
        self.settings_calls
            .visibility_changed(self.context, section, visible, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn edit_browser_setting(
        &self,
        request: std::num::NonZeroU64,
        setting: kr_core::model::browser_settings::BrowserSetting,
        value: u32,
        cx: &mut App,
    ) {
        let _ = self
            .settings_calls
            .edit_setting(self.context, request, setting, value, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn invoke_settings_action(
        &self,
        request: std::num::NonZeroU64,
        action: kr_core::model::browser_settings::SettingsAction,
        cx: &mut App,
    ) {
        let _ = self
            .settings_calls
            .invoke_action(self.context, request, action, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn request_default_browser(&self, cx: &mut App) {
        let _ = self
            .settings_calls
            .request_default_browser(self.context, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn set_default_search_engine(
        &self,
        engine: kr_core::core::ids::SearchEngineId,
        cx: &mut App,
    ) {
        let _ = self
            .settings_calls
            .set_default_search_engine(self.context, engine.get(), cx);
    }

    /// Whether the host rounds the page's top and bottom corners apart.
    pub(super) const fn supports_content_radii(&self) -> bool {
        self.set_content_bounds_with_radii.is_some()
    }

    pub(super) const fn supports_suggestion_snapshots(&self) -> bool {
        self.accept_suggestion_snapshot.is_some()
    }

    pub(super) const fn can_delete_suggestion_snapshot(&self) -> bool {
        self.supports_suggestion_snapshots() && self.delete_suggestion_snapshot.is_some()
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) const fn can_switch_space(&self) -> bool {
        self.switch_space.is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn request_tab_rename(&self, tab: TabId, cx: &mut App) {
        if let Some(callback) = self.request_tab_rename {
            host_call(cx, || {
                // SAFETY: The callback belongs to the live browser context.
                unsafe { callback(self.context, tab.get()) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn rename_tab(&self, tab: TabId, title: &str, cx: &mut App) -> CoreResult {
        let Some(callback) = self.rename_tab else {
            return Err(Error::new(ErrorCode::Unsupported, "tab rename unsupported"));
        };
        let code = host_call(cx, || {
            // SAFETY: The context is live and the title remains borrowed until return.
            unsafe { callback(self.context, tab.get(), borrow_str(title)) }
        });
        map_kr_result(code, "tab rename unsupported", "tab rename rejected")
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) const fn can_folders(&self) -> bool {
        self.folder_command.is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) const fn can_answer_glance_prompt(&self) -> bool {
        self.answer_glance_prompt.is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn answer_glance_prompt(&self, keep: bool, cx: &mut App) {
        if let Some(callback) = self.answer_glance_prompt {
            host_call(cx, || {
                // SAFETY: This callback and context belong to the live host.
                unsafe { callback(self.context, keep) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(dead_code, reason = "Read by the embedded multi-page bridge")
    )]
    pub(super) const fn multi_page_capabilities(&self) -> (bool, bool, bool) {
        let complete = KrMultiPageCapability_KR_MULTI_PAGE_COMPLETE.cast_unsigned();
        let splits_bit = KrMultiPageCapability_KR_MULTI_PAGE_SPLITS.cast_unsigned();
        let glance_bit = KrMultiPageCapability_KR_MULTI_PAGE_GLANCE.cast_unsigned();
        let snap_bit = KrMultiPageCapability_KR_MULTI_PAGE_SNAP_LAYOUTS.cast_unsigned();
        let has_complete = (self.multi_page_capabilities_bits & complete) == complete;
        (
            has_complete && (self.multi_page_capabilities_bits & splits_bit) != 0,
            has_complete && (self.multi_page_capabilities_bits & glance_bit) != 0,
            (self.multi_page_capabilities_bits & snap_bit) != 0,
        )
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn activate_tab(&self, cx: &mut App, tab: TabId) {
        if let Some(callback) = self.activate_tab {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, tab.get()) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn close_tab(&self, cx: &mut App, tab: TabId) {
        if let Some(callback) = self.close_tab {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, tab.get()) };
            });
        }
    }

    pub(super) fn new_tab(&self, cx: &mut App) {
        if let Some(callback) = self.new_tab {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn move_tab(
        &self,
        cx: &mut App,
        tab: TabId,
        space: Option<SpaceId>,
        to_index: usize,
    ) {
        if let Some(callback) = self.move_tab {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe {
                    callback(
                        self.context,
                        tab.get(),
                        space.map_or(0, SpaceId::get),
                        to_index,
                    );
                };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn set_tab_flags(
        &self,
        cx: &mut App,
        tab: TabId,
        mask: Flags<TabFlag>,
        values: Flags<TabFlag>,
    ) {
        if let Some(callback) = self.set_tab_flags {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, tab.get(), mask.bits(), values.bits()) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn switch_space(&self, cx: &mut App, space: SpaceId) {
        if let Some(callback) = self.switch_space {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, space.get()) };
            });
        }
    }

    pub(super) fn navigate(&self, cx: &mut App, text: &str, disposition: Disposition) {
        if let Some(callback) = self.navigate {
            let text = borrow_str(text);
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell and `text` stays live for the call.
                unsafe { callback(self.context, text, disposition as u32) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn nav_command(&self, cx: &mut App, command: NavCommand) {
        if let Some(callback) = self.nav_command {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, command as u32) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn set_layout_prefs(&self, cx: &mut App, prefs: LayoutPrefs) {
        let Some(callback) = self.set_layout_prefs else {
            return;
        };
        let payload = KrLayoutPrefs {
            struct_size: size_of::<KrLayoutPrefs>(),
            flags: prefs.flags.bits(),
            sidebar_width: prefs.sidebar_width.unwrap_or(0.0),
        };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `payload` stays live for the call.
            unsafe { callback(self.context, &raw const payload) };
        });
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn move_space(&self, cx: &mut App, space: SpaceId, to_index: usize) -> CoreResult {
        let Some(callback) = self.move_space else {
            return Err(Error::new(ErrorCode::Unsupported, "move_space unsupported"));
        };
        let code = host_call(cx, || {
            // SAFETY: The host context belongs to this live shell on the current UI thread.
            unsafe { callback(self.context, space.get(), to_index) }
        });
        map_kr_result(code, "move_space unsupported", "move_space was rejected")
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn move_space_tab(
        &self,
        cx: &mut App,
        tab: TabId,
        space: SpaceId,
        to_index: usize,
    ) -> CoreResult {
        let Some(callback) = self.move_space_tab else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "move_space_tab unsupported",
            ));
        };
        let code = host_call(cx, || {
            // SAFETY: The host context belongs to this live shell on the current UI thread.
            unsafe { callback(self.context, tab.get(), space.get(), to_index) }
        });
        map_kr_result(
            code,
            "move_space_tab unsupported",
            "move_space_tab was rejected",
        )
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn folder_command(&self, cx: &mut App, command: &FolderCommand<'_>) -> CoreResult {
        let Some(callback) = self.folder_command else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Folders are unavailable",
            ));
        };
        let payload = KrFolderCommand {
            struct_size: size_of::<KrFolderCommand>(),
            kind: command.kind as u32,
            folder: command.folder.map_or(0, FolderId::get),
            parent: command.parent.map_or(0, FolderId::get),
            tab: command.tab.map_or(0, TabId::get),
            space: command.space.map_or(0, SpaceId::get),
            index: command.index,
            name: borrow_str(command.name),
            glyph: borrow_str(command.glyph),
            collapsed: command.collapsed,
            live_kind: command.live_kind as u32,
            live_source: borrow_str(command.live_source),
            live_interval_minutes: command.live_interval_minutes,
            live_max_items: command.live_max_items,
        };
        let code = host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `payload` + string slices stay live for the call.
            unsafe { callback(self.context, &raw const payload) }
        });
        map_kr_result(
            code,
            "Folders are unavailable",
            "Folder command was rejected",
        )
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn multi_page_command(
        &self,
        cx: &mut App,
        command: &KrMultiPageCommand,
    ) -> CoreResult {
        let Some(callback) = self.multi_page_command else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Multi-page commands are unavailable",
            ));
        };
        let code = host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `command` stays live for the call.
            unsafe { callback(self.context, command) }
        });
        if code == KrResult_KR_ERR_INVALID_ARGUMENT {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Multi-page command was rejected",
            ));
        }
        map_kr_result(
            code,
            "Multi-page commands are unavailable",
            "Multi-page command was rejected",
        )
    }

    pub(super) fn query_suggestions(&self, cx: &mut App, request: NonZeroU32, text: &str) {
        if let Some(callback) = self.query_suggestions {
            let text = borrow_str(text);
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell and `text` stays live for the call.
                unsafe { callback(self.context, request.get(), text) };
            });
        }
    }

    pub(super) fn accept_suggestion(
        &self,
        cx: &mut App,
        request: Option<NonZeroU32>,
        index: usize,
        disposition: Disposition,
    ) {
        if let Some(callback) = self.accept_suggestion {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe {
                    callback(
                        self.context,
                        request.map_or(0, NonZeroU32::get),
                        index,
                        disposition as u32,
                    );
                }
            });
        }
    }

    pub(super) fn focus_page(&self, cx: &mut App) {
        if let Some(callback) = self.focus_page {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context) };
            });
        }
    }

    pub(super) fn address_state_changed(&self, cx: &mut App, state: &OwnedAddressState) {
        let Some(callback) = self.address_state_changed else {
            return;
        };
        let payload = KrAddressState {
            struct_size: size_of::<KrAddressState>(),
            flags: state.flags,
            request_id: state.request_id,
            text: borrow_str(&state.text),
            selection_start: state.selection.start,
            selection_end: state.selection.end,
            edit_revision: state.edit_revision,
            composing: state.selection.composing,
        };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `payload` stays live for the call.
            unsafe { callback(self.context, &raw const payload) };
        });
    }

    pub(super) fn cancel_suggestions(&self, cx: &mut App, request: NonZeroU32) {
        if let Some(callback) = self.cancel_suggestions {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, request.get()) };
            });
        }
    }

    pub(super) fn accept_suggestion_snapshot(
        &self,
        cx: &mut App,
        request: NonZeroU32,
        generation: u64,
        index: usize,
        disposition: Disposition,
    ) {
        if let Some(callback) = self.accept_suggestion_snapshot {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe {
                    callback(
                        self.context,
                        request.get(),
                        generation,
                        index,
                        disposition as u32,
                    );
                }
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "EmbedBrowser::select_suggestion_snapshot is wired under embed-shell"
        )
    )]
    pub(super) fn select_suggestion_snapshot(
        &self,
        cx: &mut App,
        request: NonZeroU32,
        generation: u64,
        index: usize,
    ) {
        if let Some(callback) = self.select_suggestion_snapshot {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, request.get(), generation, index) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "EmbedBrowser::delete_suggestion is wired under embed-shell"
        )
    )]
    pub(super) fn delete_suggestion_snapshot(
        &self,
        cx: &mut App,
        request: NonZeroU32,
        generation: u64,
        index: usize,
    ) {
        if self.can_delete_suggestion_snapshot()
            && let Some(callback) = self.delete_suggestion_snapshot
        {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, request.get(), generation, index) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "EmbedBrowser::invoke_action is wired under embed-shell"
        )
    )]
    pub(super) fn invoke_action(&self, cx: &mut App, action: ActionId, bounds: Rect) {
        let Some(callback) = self.invoke_action else {
            return;
        };
        let anchor = KrRect {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell on the current UI thread.
            unsafe { callback(self.context, action.get(), anchor) };
        });
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "EmbedBrowser::forward_address_key is wired under embed-shell"
        )
    )]
    pub(super) fn handle_address_key(&self, cx: &mut App, key: u32, modifiers: u32) -> bool {
        let Some(callback) = self.handle_address_key else {
            return false;
        };
        // `forward_address_key` runs inside `CommandBarView`'s key handler entity lease,
        // so defer draining any synchronous ABI re-entry until the lease releases.
        let handled = host_call_without_app(|| {
            // SAFETY: The host context belongs to this live shell on the current UI thread.
            unsafe { callback(self.context, key, modifiers) }
        });
        cx.defer(crate::reentrancy::flush_in_app);
        handled
    }

    pub(super) fn request_menu(&self, cx: &mut App, request: MenuRequest) -> bool {
        let Some(callback) = self.request_menu else {
            return false;
        };
        let anchor = KrRect {
            x: request.anchor.x,
            y: request.anchor.y,
            width: request.anchor.width,
            height: request.anchor.height,
        };
        // The New Tab menu is built here around the browser's Library menu.
        let kind = if request.kind == MenuKind::NewTab {
            MenuKind::Library
        } else {
            request.kind
        };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell on the current UI thread.
            unsafe {
                callback(
                    self.context,
                    request.id.get(),
                    kind as u32,
                    request.target,
                    anchor,
                );
            }
        });
        true
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn menu_command(&self, cx: &mut App, id: NonZeroU32, command_id: i32) {
        if let Some(callback) = self.menu_command {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, id.get(), command_id) };
            });
        }
    }

    pub(super) fn menu_closed(&self, cx: &mut App, id: NonZeroU32) {
        if let Some(callback) = self.close_menu {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, id.get()) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2a EmbedBrowser wiring is gated behind embed-shell"
        )
    )]
    pub(super) fn window_command(&self, cx: &mut App, command: WindowCommand) {
        if let Some(callback) = self.window_command {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, command as u32) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2c geometry publication is wired under embed-shell"
        )
    )]
    pub(super) fn set_shell_metrics(
        &self,
        cx: &mut App,
        minimum_client_width: f32,
        minimum_client_height: f32,
    ) {
        let Some(callback) = self.set_shell_metrics else {
            return;
        };
        let payload = KrShellMetrics {
            struct_size: size_of::<KrShellMetrics>(),
            minimum_client_width,
            minimum_client_height,
        };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `payload` stays live for the call.
            unsafe { callback(self.context, &raw const payload) };
        });
    }

    /// The window gradient's two corner colours (`browser_port.cpp:237`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn set_window_background(&self, cx: &mut App, start: KrColor, end: KrColor) {
        if let Some(callback) = self.set_window_background {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, start, end) };
            });
        }
    }

    /// The active Space's theme for host-drawn surfaces (`browser_port.cpp:74`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn set_window_theme(&self, cx: &mut App, theme: &KrWorkspaceTheme, dark: bool) {
        if let Some(callback) = self.set_window_theme {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell and `theme` stays live for the call.
                unsafe { callback(self.context, theme, dark) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) const fn can_set_window_backdrop(&self) -> bool {
        self.set_window_backdrop.is_some()
    }

    /// The backdrop the host paints behind the chrome and page card
    /// (`browser_backdrop_port.cpp`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn set_window_backdrop(&self, cx: &mut App, backdrop: &KrWindowBackdrop) {
        if let Some(callback) = self.set_window_backdrop {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell; `backdrop`, its layers and
                // its grain pixels stay live for the call.
                unsafe { callback(self.context, backdrop) };
            });
        }
    }

    #[cfg_attr(
        not(feature = "embed-shell"),
        expect(
            dead_code,
            reason = "Task 2c geometry publication is wired under embed-shell"
        )
    )]
    pub(super) fn set_content_bounds(
        &self,
        cx: &mut App,
        bounds: Rect,
        top_radius: f32,
        bottom_radius: f32,
    ) {
        let rect = KrRect {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        };
        if let Some(callback) = self.set_content_bounds_with_radii {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, rect, top_radius, bottom_radius) };
            });
        } else if let Some(callback) = self.set_content_bounds {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context, rect, bottom_radius) };
            });
        }
    }

    #[expect(
        dead_code,
        reason = "Win32 owns frame hit testing (shell.cpp:1237, shell_view.cpp:1219); method stays preserved"
    )]
    pub(super) fn set_drag_regions(&self, cx: &mut App, regions: &[Rect]) {
        let Some(callback) = self.set_drag_regions else {
            return;
        };
        let mut raw = Vec::with_capacity(regions.len());
        for region in regions {
            raw.push(KrRect {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
            });
        }
        let ptr = if raw.is_empty() { null() } else { raw.as_ptr() };
        host_call(cx, || {
            // SAFETY: The host context belongs to this live shell and `raw` stays live for the call.
            unsafe { callback(self.context, ptr, raw.len()) };
        });
    }

    pub(super) fn refresh_downloads(&self, cx: &mut App) {
        if let Some(callback) = self.refresh_downloads {
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell on the current UI thread.
                unsafe { callback(self.context) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn request_tab_preview(&self, cx: &mut App, request_id: u32, tab: TabId) {
        if let Some(callback) = self.request_tab_preview {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, request_id, tab.get()) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn cancel_tab_preview(&self, cx: &mut App, request_id: u32) {
        if let Some(callback) = self.cancel_tab_preview {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, request_id) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn request_tab_switcher_previews(
        &self,
        cx: &mut App,
        request_id: u32,
        tabs: &[TabId],
    ) {
        let Some(callback) = self.request_tab_switcher_previews else {
            return;
        };
        let ids: Vec<u64> = tabs.iter().map(|id| id.get()).collect();
        let ptr = if ids.is_empty() { null() } else { ids.as_ptr() };
        host_call(cx, || {
            // SAFETY: Host context and `ids` slice stay live for the call.
            unsafe { callback(self.context, request_id, ptr, ids.len()) };
        });
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn cancel_tab_switcher_previews(&self, cx: &mut App, request_id: u32) {
        if let Some(callback) = self.cancel_tab_switcher_previews {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, request_id) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn task_manager_visibility_changed(&self, cx: &mut App, visible: bool) {
        if let Some(callback) = self.task_manager_visibility_changed {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, visible) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn activate_task(&self, cx: &mut App, task: u64) {
        if let Some(callback) = self.activate_task {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, task) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn end_tasks(&self, cx: &mut App, tasks: &[u64]) -> CoreResult {
        let Some(callback) = self.end_tasks else {
            return Err(Error::new(ErrorCode::Unsupported, "end_tasks unsupported"));
        };
        let ptr = if tasks.is_empty() {
            null()
        } else {
            tasks.as_ptr()
        };
        let code = host_call(cx, || {
            // SAFETY: Host context and `tasks` slice stay live for the call.
            unsafe { callback(self.context, ptr, tasks.len()) }
        });
        map_kr_result(code, "end_tasks unsupported", "end_tasks rejected")
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn site_permissions_visibility_changed(
        &self,
        cx: &mut App,
        origin: &str,
        visible: bool,
    ) {
        if let Some(callback) = self.site_permissions_visibility_changed {
            let text = borrow_str(origin);
            host_call(cx, || {
                // SAFETY: Host context and borrowed `origin` stay live for the call.
                unsafe { callback(self.context, text, visible) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn set_site_permission(&self, cx: &mut App, id: u64, setting: u32) -> CoreResult {
        let Some(callback) = self.set_site_permission else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "set_site_permission unsupported",
            ));
        };
        let code = host_call(cx, || {
            // SAFETY: Host context is live on this UI thread.
            unsafe { callback(self.context, id, setting) }
        });
        map_kr_result(
            code,
            "set_site_permission unsupported",
            "set_site_permission rejected",
        )
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn reset_site_permissions(&self, cx: &mut App, origin: &str) -> CoreResult {
        let Some(callback) = self.reset_site_permissions else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "reset_site_permissions unsupported",
            ));
        };
        let text = borrow_str(origin);
        let code = host_call(cx, || {
            // SAFETY: Host context and borrowed `origin` stay live for the call.
            unsafe { callback(self.context, text) }
        });
        map_kr_result(
            code,
            "reset_site_permissions unsupported",
            "reset_site_permissions rejected",
        )
    }

    #[cfg(feature = "embed-shell")]
    pub(super) const fn can_respond_to_permission_prompt(&self) -> bool {
        self.permission_prompt_response.is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn permission_prompt_response(&self, cx: &mut App, request_id: u64, decision: u32) {
        if let Some(callback) = self.permission_prompt_response {
            host_call(cx, || {
                // SAFETY: Host context is live on this UI thread.
                unsafe { callback(self.context, request_id, decision) };
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) const fn can_unhandled_key(&self) -> bool {
        self.unhandled_key.is_some()
    }

    /// Forwards an unhandled chrome key message to the host.
    ///
    /// `ShellHost::forward_unhandled_key` runs during GPUI's root key dispatch
    /// without an `&mut App` parameter, so this enters `host_call_without_app`
    /// (`HOST_CALL_DEPTH`) to queue any synchronous ABI callbacks instead of
    /// borrowing `App` re-entrantly; callers drain queued work after dispatch.
    #[cfg(feature = "embed-shell")]
    pub(super) fn unhandled_key(&self, native_message: *const c_void) -> bool {
        let Some(callback) = self.unhandled_key else {
            return false;
        };
        host_call_without_app(|| {
            // SAFETY: The host context belongs to this live shell and `native_message` points to
            // a live Win32 `MSG` copy for the duration of this synchronous callback.
            unsafe { callback(self.context, native_message) }
        })
    }
}

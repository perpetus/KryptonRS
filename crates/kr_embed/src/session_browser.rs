//! `kr_shell::Browser` implementation backed by `kr_embed`'s C ABI host callbacks.

use std::{cell::RefCell, mem::size_of, num::NonZeroU32, ptr::null, rc::Rc};

use gpui::{App, Context, WeakEntity};
use kr_abi_types::{
    KrAddressKey, KrAddressKey_KR_ADDRESS_KEY_BACKSPACE, KrAddressKey_KR_ADDRESS_KEY_CONTROL,
    KrAddressKey_KR_ADDRESS_KEY_DELETE_MATCH, KrAddressKey_KR_ADDRESS_KEY_DOWN,
    KrAddressKey_KR_ADDRESS_KEY_ESCAPE, KrAddressKey_KR_ADDRESS_KEY_PAGE_DOWN,
    KrAddressKey_KR_ADDRESS_KEY_PAGE_UP, KrAddressKey_KR_ADDRESS_KEY_TAB,
    KrAddressKey_KR_ADDRESS_KEY_UP, KrMultiPageCommand,
    KrMultiPageCommandKind_KR_MULTI_PAGE_CHOOSE_SPLIT_LAYOUT,
    KrMultiPageCommandKind_KR_MULTI_PAGE_CLOSE_GLANCE,
    KrMultiPageCommandKind_KR_MULTI_PAGE_EDIT_SPLIT,
    KrMultiPageCommandKind_KR_MULTI_PAGE_EXPAND_GLANCE,
    KrMultiPageCommandKind_KR_MULTI_PAGE_NEW_SPLIT,
    KrMultiPageCommandKind_KR_MULTI_PAGE_OPEN_GLANCE,
    KrMultiPageCommandKind_KR_MULTI_PAGE_SET_SPLIT_LAYOUT,
    KrMultiPageCommandKind_KR_MULTI_PAGE_SPLIT_GLANCE, KrSplitEdit,
    KrSplitEditKind_KR_SPLIT_ACTIVATE, KrSplitEditKind_KR_SPLIT_DETACH,
    KrSplitEditKind_KR_SPLIT_INSERT, KrSplitEditKind_KR_SPLIT_MOVE, KrSplitEditKind_KR_SPLIT_PLACE,
    KrSplitEditKind_KR_SPLIT_RESIZE, KrSplitEditKind_KR_SPLIT_SET_LAYOUT,
    KrSplitEditKind_KR_SPLIT_SET_WORKSPACE, KrSplitEditKind_KR_SPLIT_UNSPLIT, KrSplitMember,
};
use kr_core::{
    core::{
        flags::Flags,
        geometry::Rect,
        ids::{ActionId, DownloadId, LibraryItemId, MediaId, SpaceId, TabId, TaskId},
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
            split::{MAX_SPLIT_MEMBERS, SplitEdit},
        },
        navigation::{Disposition, NavCommand},
        routing::RoutingDraft,
        tabs::TabFlag,
        window::{Anchor, WindowCommand},
    },
    state::store::{Changes, LibraryHistoryQuery, MenuRequest, SidebarToggleOutcome},
};
use kr_shell::{Browser, MultiPageCapabilities, MultiPageCommand, ShellSession};

use crate::{
    browser_abi::{BrowserCallbacks, OwnedAddressState, borrow_str},
    registry::ShellId,
    shell::read_live,
};

/// Bridges `kr_shell` UI intents to the host browser's `KrBrowser` table.
///
/// Fire-and-forget intents run inside `cx.defer` outside any entity lease.
/// Fallible commands record an active host-callout guard so any synchronous host
/// re-entry queues instead of double-borrowing `App` or [`ShellSession`].
pub(super) struct EmbedBrowser {
    id: ShellId,
    host: Rc<BrowserCallbacks>,
    session: RefCell<Option<WeakEntity<ShellSession>>>,
}

impl EmbedBrowser {
    pub(super) fn new(id: ShellId, host: Rc<BrowserCallbacks>) -> Self {
        Self {
            id,
            host,
            session: RefCell::new(None),
        }
    }

    pub(super) fn attach_session(&self, session: WeakEntity<ShellSession>) {
        *self.session.borrow_mut() = Some(session);
    }

    fn defer_host(&self, cx: &mut App, action: impl FnOnce(&BrowserCallbacks, &mut App) + 'static) {
        let host = Rc::clone(&self.host);
        cx.defer(move |cx| action(&host, cx));
    }

    fn schedule_address_open(
        &self,
        require_active_tab: bool,
        cx: &mut App,
        action: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let id = self.id;
        let captured = read_live(id, |shell| {
            let snap = shell.snapshot();
            let presented = snap.presented;
            let active_tab = snap.active_tab;
            let generation = presented
                .then(|| shell.address_focus_generation(false))
                .flatten();
            (presented, generation, active_tab)
        });
        let Some((true, Some(expected_generation), expected_tab)) = captured else {
            return;
        };
        if require_active_tab && expected_tab.is_none() {
            return;
        }
        let Some(session) = self.session.borrow().clone() else {
            return;
        };
        cx.defer(move |cx| {
            // User-initiated requests (`OnCommandBarRequested` / `OnAddressPointerRequested`,
            // `shell.cpp:756-763`) compare only the interaction generation (`false`), unlike
            // host-driven automatic new-tab focus (`defer_address_focus` /
            // `AutomaticAddressFocusGeneration`, `address_controller.cpp:25-41`), which checks
            // `address_focus_generation(true)` and would reject clicks while capture is held.
            let still_eligible = read_live(id, |shell| {
                shell.snapshot().presented
                    && shell.address_focus_generation(false) == Some(expected_generation)
            })
            .unwrap_or(false);
            if !still_eligible {
                return;
            }
            let Some(session) = session.upgrade() else {
                return;
            };
            session.update(cx, |s, cx| {
                if !s.presented() {
                    return;
                }
                let current_tab = s.store().tabs().active();
                if (require_active_tab && current_tab.is_none()) || current_tab != expected_tab {
                    return;
                }
                action(s, cx);
            });
        });
    }
}

impl kr_shell::AssistantBrowser for EmbedBrowser {
    fn assistant_command(&self, command: kr_core::model::agent::AgentCommand, cx: &mut App) {
        if let Err(error) = self.host.assistant_command(&command, cx) {
            log::warn!("embed: {error}");
        }
    }

    fn place_chat(&self, placement: kr_shell::ChatPlacement, cx: &mut App) {
        self.host.place_chat(placement, cx);
    }
}

impl Browser for EmbedBrowser {
    fn can_edit_workspace_theme(&self) -> bool {
        self.host.can_edit_workspace_theme()
    }

    fn can_edit_workspaces(&self) -> bool {
        self.host.can_edit_workspaces()
    }

    fn edit_workspace(
        &self,
        kind: kr_core::model::workspace_editor::WorkspaceEditKind,
        space: &kr_core::model::space::Space,
        cx: &mut App,
    ) {
        self.host.edit_workspace(kind, space, cx);
    }

    fn can_draft_space(&self) -> bool {
        self.host.can_draft_space()
    }

    fn begin_space_draft(
        &self,
        request: std::num::NonZeroU64,
        seed: &kr_core::model::space::Space,
        cx: &mut App,
    ) -> bool {
        self.host.begin_space_draft(request, seed, cx)
    }

    fn finish_space_draft(&self, space: SpaceId, commit: bool, cx: &mut App) -> bool {
        self.host.finish_space_draft(space, commit, cx)
    }

    fn can_set_space_profiles(&self) -> bool {
        self.host.can_set_space_profiles()
    }

    fn create_space(
        &self,
        space: &kr_core::model::space::Space,
        profile: Option<kr_core::core::ids::ProfileId>,
        name: &str,
        cx: &mut App,
    ) {
        self.host.create_space(space, profile, name, cx);
    }

    fn set_space_profile(
        &self,
        space: SpaceId,
        profile: Option<kr_core::core::ids::ProfileId>,
        name: &str,
        cx: &mut App,
    ) {
        self.host.set_space_profile(space, profile, name, cx);
    }

    fn can_set_tab_icon(&self) -> bool {
        self.host.can_set_tab_icon()
    }

    fn set_tab_icon(&self, tab: TabId, glyph: &str, cx: &mut App) {
        self.host.set_tab_icon(tab, glyph, cx);
    }

    fn request_default_container(&self, space: SpaceId, cx: &mut App) {
        self.host.request_default_container(space, cx);
    }

    fn set_space_default_container(
        &self,
        space: SpaceId,
        profile: kr_core::core::ids::ProfileId,
        id: &str,
        cx: &mut App,
    ) -> CoreResult {
        self.host.set_default_container(space, profile, id, cx)
    }

    fn edit_workspace_theme(
        &self,
        space: Option<SpaceId>,
        theme: &kr_core::model::workspace_theme::WorkspaceTheme,
        commit: bool,
        cx: &mut App,
    ) {
        self.host.edit_workspace_theme(space, theme, commit, cx);
    }

    fn can_edit_boost(&self) -> bool {
        self.host.can_edit_boost()
    }

    fn edit_boost(
        &self,
        kind: kr_core::model::boost::BoostEdit,
        draft: &kr_core::model::boost::BoostDraft,
        cx: &mut App,
    ) -> bool {
        self.host.edit_boost(kind, draft, cx)
    }
    fn activate_tab(&self, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.activate_tab(cx, tab));
    }

    fn close_tab(&self, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.close_tab(cx, tab));
    }

    fn new_tab(&self, cx: &mut App) {
        self.defer_host(cx, BrowserCallbacks::new_tab);
    }

    fn set_anchors(&self, anchors: Vec<Anchor>, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.set_anchors(cx, &anchors));
    }

    fn can_sleep_tabs(&self) -> bool {
        self.host.can_sleep_tabs()
    }

    fn sleep_tab(&self, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.sleep_tab(cx, tab));
    }

    fn can_reset_pinned_tabs(&self) -> bool {
        self.host.can_reset_pinned_tabs()
    }

    fn reset_pinned_tab(&self, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.reset_pinned_tab(cx, tab));
    }

    fn can_open_container_tab(&self) -> bool {
        self.host.can_open_container_tab()
    }

    fn new_tab_in_container(&self, choice: &ContainerChoice, cx: &mut App) {
        let choice = choice.clone();
        self.defer_host(cx, move |host, cx| host.new_tab_in_container(cx, &choice));
    }

    fn can_choose_container(&self) -> bool {
        self.host.can_choose_container()
    }

    fn choose_container(&self, choice: &ContainerChoice, cx: &mut App) -> CoreResult {
        self.host.choose_container(cx, choice)
    }

    fn move_tab(&self, tab: TabId, space: Option<SpaceId>, to_index: usize, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.move_tab(cx, tab, space, to_index));
    }

    fn set_tab_flags(
        &self,
        tab: TabId,
        mask: Flags<TabFlag>,
        values: Flags<TabFlag>,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.set_tab_flags(cx, tab, mask, values);
        });
    }

    fn navigate(&self, text: &str, disposition: Disposition, cx: &mut App) {
        let text = text.to_owned();
        self.defer_host(cx, move |host, cx| host.navigate(cx, &text, disposition));
    }

    fn nav_command(&self, command: NavCommand, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.nav_command(cx, command));
    }

    fn request_address(&self, cx: &mut App) {
        self.schedule_address_open(true, cx, |s, cx| s.focus_address(true, cx));
    }

    fn request_address_edit_menu(&self, position: Rect, cx: &mut App) {
        let id = self.id;
        self.schedule_address_open(true, cx, move |session, cx| {
            let Some(generation) =
                read_live(id, |shell| shell.address_focus_generation(false)).flatten()
            else {
                return;
            };
            session.focus_address_edit_menu(
                position,
                move || {
                    read_live(id, |shell| shell.address_focus_generation(false))
                        == Some(Some(generation))
                },
                cx,
            );
        });
    }

    fn request_command_bar(&self, cx: &mut App) {
        self.schedule_address_open(false, cx, ShellSession::open_launcher);
    }

    fn request_security_menu(&self, _cx: &mut App) {
        log::debug!("embed: request_security_menu not in this build (Phase 6 menus)");
    }

    fn supports_content_radii(&self) -> bool {
        self.host.supports_content_radii()
    }

    fn supports_suggestion_snapshots(&self) -> bool {
        self.host.supports_suggestion_snapshots()
    }

    fn focus_page(&self, cx: &mut App) {
        self.defer_host(cx, BrowserCallbacks::focus_page);
    }

    fn query_suggestions(&self, request: NonZeroU32, text: &str, cx: &mut App) {
        let text = text.to_owned();
        self.defer_host(cx, move |host, cx| {
            host.query_suggestions(cx, request, &text);
        });
    }

    fn cancel_suggestions(&self, request: NonZeroU32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.cancel_suggestions(cx, request));
    }

    fn accept_suggestion(
        &self,
        request: Option<NonZeroU32>,
        index: usize,
        disposition: Disposition,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.accept_suggestion(cx, request, index, disposition);
        });
    }

    fn accept_suggestion_snapshot(
        &self,
        request: NonZeroU32,
        generation: u64,
        index: usize,
        disposition: Disposition,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.accept_suggestion_snapshot(cx, request, generation, index, disposition);
        });
    }

    fn select_suggestion_snapshot(
        &self,
        request: NonZeroU32,
        generation: u64,
        index: usize,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.select_suggestion_snapshot(cx, request, generation, index);
        });
    }

    fn delete_suggestion(&self, request: NonZeroU32, generation: u64, index: usize, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.delete_suggestion_snapshot(cx, request, generation, index);
        });
    }

    fn notify_address_state(
        &self,
        flags: Flags<AddressFlag>,
        request: Option<NonZeroU32>,
        text: &str,
        selection: AddressSelection,
        edit_revision: u64,
        cx: &mut App,
    ) {
        let state = OwnedAddressState::from_parts(
            flags,
            request,
            text.to_owned(),
            selection,
            edit_revision,
        );
        self.defer_host(cx, move |host, cx| host.address_state_changed(cx, &state));
    }

    fn invoke_action(&self, action: ActionId, bounds: Rect, cx: &mut App) {
        // The press that closed an extension's popup must not open it again on
        // release.
        if read_live(self.id, |shell| shell.take_extension_popup_press(action)).unwrap_or(false) {
            return;
        }
        self.defer_host(cx, move |host, cx| host.invoke_action(cx, action, bounds));
    }

    fn can_move_extension_action(&self) -> bool {
        self.host.can_move_extension_action()
    }

    fn move_extension_action(&self, action: ActionId, pinned: bool, index: usize, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.move_extension_action(cx, action, pinned, index);
        });
    }

    fn download_command(&self, id: DownloadId, command: DownloadCommand, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.download_command(cx, id, command));
    }

    fn media_command(&self, id: MediaId, command: MediaCommand, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.media_command(cx, id, command));
    }

    fn media_seek(&self, id: MediaId, seconds: f64, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.media_seek(cx, id, seconds));
    }

    fn forward_address_key(
        &self,
        key: AddressKey,
        modifiers: Flags<AddressModifier>,
        cx: &mut App,
    ) -> bool {
        self.host
            .handle_address_key(cx, raw_address_key(key).cast_unsigned(), modifiers.bits())
    }

    fn resize_sidebar(&self, width: f32, cx: &mut App) {
        let session = self.session.borrow().clone();
        let host = Rc::clone(&self.host);
        cx.defer(move |cx| {
            let Some(session) = session.as_ref().and_then(WeakEntity::upgrade) else {
                return;
            };
            // Matches `Shell::OnSidebarResized` (`shell.cpp:950-965`).
            let Some(next) = session.read(cx).store().sidebar_resize_prefs(width) else {
                return;
            };
            host.set_layout_prefs(cx, next);
        });
    }

    fn toggle_sidebar(&self, toggle: SidebarToggle, cx: &mut App) {
        let session = self.session.borrow().clone();
        let host = Rc::clone(&self.host);
        cx.defer(move |cx| {
            let Some(session) = session.as_ref().and_then(WeakEntity::upgrade) else {
                return;
            };
            // Matches `Shell::OnSidebarToggled` (`shell.cpp:928-948`).
            let outcome = session.update(cx, |s, cx| {
                s.update_store(cx, |store| match store.toggle_sidebar(toggle) {
                    SidebarToggleOutcome::LocalChanges(changes) => (changes, None),
                    SidebarToggleOutcome::SetLayoutPrefs(prefs) => (Changes::EMPTY, Some(prefs)),
                    SidebarToggleOutcome::Ignored => (Changes::EMPTY, None),
                })
            });
            if let Some(next) = outcome {
                host.set_layout_prefs(cx, next);
            }
        });
    }

    fn can_switch_space(&self) -> bool {
        self.host.can_switch_space()
    }

    fn select_space(&self, space: SpaceId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.switch_space(cx, space));
    }

    fn move_space(&self, space: SpaceId, to_index: usize, cx: &mut App) -> CoreResult {
        self.host.move_space(cx, space, to_index)
    }

    fn move_space_tab(
        &self,
        tab: TabId,
        space: SpaceId,
        to_index: usize,
        cx: &mut App,
    ) -> CoreResult {
        self.host.move_space_tab(cx, tab, space, to_index)
    }

    fn request_space_menu(&self, _space: Option<SpaceId>, _cx: &mut App) {
        log::debug!("embed: request_space_menu awaits anchored menu request");
    }

    fn request_tab_rename(&self, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.request_tab_rename(tab, cx));
    }

    fn rename_tab(&self, tab: TabId, title: &str, cx: &mut App) -> CoreResult {
        self.host.rename_tab(tab, title, cx)
    }

    fn can_folders(&self) -> bool {
        self.host.can_folders()
    }

    fn folder_command(&self, command: &FolderCommand<'_>, cx: &mut App) -> CoreResult {
        self.host.folder_command(cx, command)
    }

    fn multi_page_capabilities(&self) -> MultiPageCapabilities {
        let (splits, glance, snap_layouts) = self.host.multi_page_capabilities();
        MultiPageCapabilities {
            splits,
            glance,
            snap_layouts,
        }
    }

    fn can_answer_glance_prompt(&self) -> bool {
        self.host.can_answer_glance_prompt()
    }

    fn answer_glance_prompt(&self, keep: bool, cx: &mut App) {
        self.host.answer_glance_prompt(keep, cx);
    }

    fn multi_page_command(&self, command: &MultiPageCommand, cx: &mut App) -> CoreResult {
        dispatch_multi_page(&self.host, cx, command)
    }

    fn drag_tab_over_page(&self, drag: &TabPageDrag, cx: &mut App) -> bool {
        self.host.drag_tab_over_page(cx, drag)
    }

    fn toggle_library(&self, cx: &mut App) {
        // The press that closed the panel must not open it again on release.
        if read_live(self.id, crate::shell::Shell::take_library_press).unwrap_or(false) {
            return;
        }
        let Some(session) = self.session.borrow().clone() else {
            return;
        };
        cx.defer(move |cx| {
            if let Err(error) = session.update(cx, ShellSession::toggle_library) {
                log::debug!("library: the session closed before its toggle ran: {error}");
            }
        });
    }

    fn library_capabilities(&self) -> LibraryCapabilities {
        self.host.library_capabilities()
    }

    fn library_visibility_changed(&self, section: LibrarySection, visible: bool, cx: &mut App) {
        self.host.library_visibility_changed(cx, section, visible);
    }

    fn library_command(
        &self,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
        cx: &mut App,
    ) {
        self.host.library_command(cx, section, item, command);
    }

    fn set_library_history_query(&self, query: &LibraryHistoryQuery, cx: &mut App) -> bool {
        self.host.set_library_history_query(cx, query)
    }

    fn load_more_library_history(&self, generation: u64, cx: &mut App) -> bool {
        self.host.load_more_library_history(cx, generation)
    }

    fn set_library_item_enabled(
        &self,
        section: LibrarySection,
        item: LibraryItemId,
        enabled: bool,
        cx: &mut App,
    ) -> bool {
        self.host
            .set_library_item_enabled(cx, section, item, enabled)
    }

    fn save_routing_rule(&self, draft: &RoutingDraft, cx: &mut App) -> bool {
        self.host.save_routing_rule(cx, draft)
    }

    fn set_library_media_view(&self, view: &LibraryMediaView, cx: &mut App) {
        self.host.set_library_media_view(cx, view);
    }

    fn refresh_downloads(&self, cx: &mut App) {
        self.defer_host(cx, BrowserCallbacks::refresh_downloads);
    }

    fn request_create_menu(&self, _cx: &mut App) {
        log::debug!("embed: request_create_menu awaits anchored menu request");
    }

    fn request_app_menu(&self, _cx: &mut App) {
        log::debug!("embed: request_app_menu awaits anchored menu request");
    }

    fn request_menu(&self, request: MenuRequest, cx: &mut App) {
        let session = self.session.borrow().clone();
        self.defer_host(cx, move |host, cx| {
            if !host.request_menu(cx, request)
                && let Some(session) = session.as_ref().and_then(WeakEntity::upgrade)
            {
                session.update(cx, |s, cx| {
                    let _retired = s.menu_unavailable(request.id, cx);
                });
            }
        });
    }

    fn menu_command(&self, id: NonZeroU32, command_id: i32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.menu_command(cx, id, command_id));
    }

    fn menu_closed(&self, id: NonZeroU32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.menu_closed(cx, id));
    }

    fn window_command(&self, command: WindowCommand, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.window_command(cx, command));
    }

    fn request_tab_preview(&self, request_id: u32, tab: TabId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.request_tab_preview(cx, request_id, tab);
        });
    }

    fn cancel_tab_preview(&self, request_id: u32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.cancel_tab_preview(cx, request_id));
    }

    fn request_inbox_preview(&self, request: NonZeroU32, tab: TabId, cx: &mut App) {
        let session = self.session.borrow().clone();
        self.defer_host(cx, move |host, cx| {
            if !host.request_inbox_preview(cx, request, tab)
                && let Some(session) = session.as_ref().and_then(WeakEntity::upgrade)
            {
                session.update(cx, |session, cx| session.close_inbox(request, cx));
            }
        });
    }

    fn cancel_inbox_preview(&self, request: NonZeroU32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.cancel_inbox_preview(cx, request));
    }

    fn run_inbox_command(&self, tab: TabId, command: &InboxCommand, cx: &mut App) {
        let command = command.clone();
        self.defer_host(cx, move |host, cx| {
            host.run_inbox_command(cx, tab, &command);
        });
    }

    fn can_dictate(&self) -> bool {
        self.host.can_dictate()
    }

    fn start_dictation(&self, request: NonZeroU32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.start_dictation(cx, request));
    }

    fn stop_dictation(&self, request: NonZeroU32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.stop_dictation(cx, request));
    }

    fn can_onboard(&self) -> bool {
        self.host.can_onboard()
    }

    fn can_import(&self) -> bool {
        self.host.can_import()
    }

    fn onboarding_visibility_changed(&self, visible: bool, cx: &mut App) {
        self.host.onboarding_visibility_changed(cx, visible);
    }

    fn start_import(
        &self,
        source: kr_core::core::ids::ImportSourceId,
        items: Flags<kr_core::model::onboarding::ImportData>,
        cx: &mut App,
    ) -> CoreResult {
        self.host.start_import(cx, source, items)
    }

    fn ask_default_browser(&self, cx: &mut App) -> CoreResult {
        self.host.ask_default_browser(cx)
    }

    fn choose_search_engine(
        &self,
        engine: kr_core::core::ids::SearchEngineId,
        cx: &mut App,
    ) -> CoreResult {
        self.host.choose_search_engine(cx, engine)
    }

    fn onboarding_finished(
        &self,
        outcome: kr_core::model::onboarding::OnboardingOutcome,
        last_step: kr_core::model::onboarding::OnboardingStep,
        cx: &mut App,
    ) {
        self.host.onboarding_finished(cx, outcome, last_step);
    }

    fn can_promote_quick_window(&self) -> bool {
        self.host.can_promote_quick_window()
    }

    fn promote_quick_window(&self, cx: &mut App) {
        self.defer_host(cx, BrowserCallbacks::promote_quick_window);
    }

    fn can_dismiss_quick_window_notice(&self) -> bool {
        self.host.can_dismiss_quick_window_notice()
    }

    fn dismiss_quick_window_notice(&self, download: Option<DownloadId>, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.dismiss_quick_window_notice(cx, download);
        });
    }

    fn request_tab_switcher_previews(&self, request_id: u32, tabs: &[TabId], cx: &mut App) {
        let owned = tabs.to_vec();
        self.defer_host(cx, move |host, cx| {
            host.request_tab_switcher_previews(cx, request_id, &owned);
        });
    }

    fn cancel_tab_switcher_previews(&self, request_id: u32, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.cancel_tab_switcher_previews(cx, request_id);
        });
    }

    fn task_manager_visibility_changed(&self, visible: bool, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.task_manager_visibility_changed(cx, visible);
        });
    }

    fn activate_task(&self, task: TaskId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.activate_task(cx, task.get()));
    }

    fn end_tasks(&self, tasks: &[TaskId], cx: &mut App) -> CoreResult {
        let ids: Vec<u64> = tasks.iter().map(|id| id.get()).collect();
        self.host.end_tasks(cx, &ids)
    }

    fn can_open_site_settings(&self) -> bool {
        self.host.can_open_site_settings()
    }

    fn open_site_settings(&self, origin: &str, cx: &mut App) {
        let owned = origin.to_owned();
        self.defer_host(cx, move |host, cx| host.open_site_settings(cx, &owned));
    }

    fn can_respond_to_permission_prompt(&self) -> bool {
        self.host.can_respond_to_permission_prompt()
    }

    fn respond_to_permission_prompt(
        &self,
        request: u64,
        decision: PermissionDecision,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.permission_prompt_response(cx, request, decision as u32);
        });
    }

    fn can_edit_appearance(&self) -> bool {
        self.host.can_edit_appearance()
    }

    fn can_edit_look(&self) -> bool {
        self.host.can_edit_look()
    }

    fn dialog_action(
        &self,
        dialog: kr_core::core::ids::DialogId,
        action: kr_core::model::browser_dialog::DialogAction,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| host.dialog_action(cx, dialog, &action));
    }

    fn find_action(&self, action: kr_core::model::find_bar::FindAction, cx: &mut App) {
        self.defer_host(cx, move |host, cx| host.find_action(cx, &action));
    }

    fn dialog_style_changed(
        &self,
        style: &kr_core::model::dialog_style::DialogStyle,
        cx: &mut App,
    ) {
        let style = *style;
        self.defer_host(cx, move |host, cx| host.dialog_style_changed(cx, &style));
    }

    fn set_interface_theme(
        &self,
        look: kr_core::model::look::InterfaceLook,
        themes: &str,
        cx: &mut App,
    ) {
        let themes = themes.to_owned();
        self.defer_host(cx, move |host, cx| {
            host.set_interface_theme(look, &themes, cx);
        });
    }

    fn can_edit_layout(&self) -> bool {
        self.host.can_edit_layout()
    }

    fn set_layout_prefs(&self, prefs: kr_core::model::layout::LayoutPrefs, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.set_layout_prefs(cx, prefs);
        });
    }

    fn can_edit_settings(&self) -> bool {
        self.host.can_edit_settings()
    }

    fn can_invoke_settings(&self) -> bool {
        self.host.can_invoke_settings()
    }

    fn can_set_default_browser(&self) -> bool {
        self.host.can_set_default_browser()
    }

    fn can_choose_search(&self) -> bool {
        self.host.can_choose_search()
    }

    fn set_appearance_prefs(
        &self,
        prefs: kr_core::model::appearance::AppearancePrefs,
        interface_font: Option<&str>,
        cx: &mut App,
    ) {
        let font = interface_font.map(str::to_owned);
        self.defer_host(cx, move |host, cx| {
            host.set_appearance_prefs(prefs, font.as_deref(), cx);
        });
    }

    fn settings_visibility_changed(
        &self,
        section: kr_core::model::settings::SettingsSection,
        visible: bool,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.settings_visibility_changed(section, visible, cx);
        });
    }

    fn edit_browser_setting(
        &self,
        request: std::num::NonZeroU64,
        setting: kr_core::model::browser_settings::BrowserSetting,
        value: u32,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.edit_browser_setting(request, setting, value, cx);
        });
    }

    fn invoke_settings_action(
        &self,
        request: std::num::NonZeroU64,
        action: kr_core::model::browser_settings::SettingsAction,
        cx: &mut App,
    ) {
        self.defer_host(cx, move |host, cx| {
            host.invoke_settings_action(request, action, cx);
        });
    }

    fn request_default_browser(&self, _request: std::num::NonZeroU64, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.request_default_browser(cx);
        });
    }

    fn set_default_search_engine(&self, engine: kr_core::core::ids::SearchEngineId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.set_default_search_engine(engine, cx);
        });
    }

    fn can_edit_privacy_features(&self) -> bool {
        self.host.can_edit_privacy_features()
    }

    fn can_relaunch_browser(&self) -> bool {
        self.host.can_relaunch_browser()
    }

    fn privacy_features_visibility_changed(&self, visible: bool, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.privacy_features_visibility_changed(cx, visible);
        });
    }

    fn set_privacy_feature(
        &self,
        id: kr_core::core::ids::PrivacyFeatureId,
        enabled: bool,
        cx: &mut App,
    ) -> CoreResult {
        self.host.set_privacy_feature(cx, id, enabled)
    }

    fn relaunch_browser(&self, cx: &mut App) {
        self.defer_host(cx, |host, cx| {
            host.relaunch_browser(cx);
        });
    }

    fn can_edit_shortcuts(&self) -> bool {
        self.host.can_edit_shortcuts()
    }

    fn request_shortcuts(&self, cx: &mut App) {
        self.defer_host(cx, |host, cx| {
            host.request_shortcuts(cx);
        });
    }

    fn set_shortcut(
        &self,
        command: u32,
        chord: kr_core::model::settings::ShortcutChord,
        replace_conflict: u32,
        cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        self.host.set_shortcut(cx, command, chord, replace_conflict)
    }

    fn unassign_shortcut(
        &self,
        command: u32,
        cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        self.host.unassign_shortcut(cx, command)
    }

    fn reset_shortcut(
        &self,
        command: u32,
        cx: &mut App,
    ) -> kr_core::model::settings::ShortcutResult {
        self.host.reset_shortcut(cx, command)
    }

    fn suspend_shortcuts(&self, suspended: bool, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            host.suspend_shortcuts(cx, suspended);
        });
    }

    fn can_edit_containers(&self) -> bool {
        self.host.can_edit_containers()
    }

    fn request_container_catalog(&self, profile: kr_core::core::ids::ProfileId, cx: &mut App) {
        self.defer_host(cx, move |host, cx| {
            if let Err(err) = host.request_containers(cx, profile) {
                log::warn!("embed: request_containers failed: {err:?}");
            }
        });
    }

    fn edit_container(
        &self,
        profile: kr_core::core::ids::ProfileId,
        kind: kr_core::model::containers::ContainerEdit,
        container: &kr_core::model::containers::Container,
        index: usize,
        cx: &mut App,
    ) -> CoreResult {
        self.host
            .edit_container(cx, profile, kind, container, index)
    }

    fn can_manage_local_models(&self) -> bool {
        self.host.can_manage_local_models()
    }

    fn manage_local_model(
        &self,
        kind: kr_core::model::local_models::LocalModelKind,
        id: u32,
        command: kr_core::model::local_models::LocalModelCommand,
        cx: &mut App,
    ) -> CoreResult {
        self.host.manage_local_model(cx, kind, id, command)
    }

    fn can_sync(&self) -> bool {
        self.host.can_sync()
    }

    fn sync_visibility_changed(&self, visible: bool, cx: &mut App) {
        self.host.sync_visibility_changed(visible, cx);
    }

    fn sync_action(&self, action: &kr_core::model::sync::SyncAction, cx: &mut App) -> CoreResult {
        self.host.sync_action(action, cx)
    }
}

const fn raw_address_key(key: AddressKey) -> KrAddressKey {
    match key {
        AddressKey::Up => KrAddressKey_KR_ADDRESS_KEY_UP,
        AddressKey::Down => KrAddressKey_KR_ADDRESS_KEY_DOWN,
        AddressKey::PageUp => KrAddressKey_KR_ADDRESS_KEY_PAGE_UP,
        AddressKey::PageDown => KrAddressKey_KR_ADDRESS_KEY_PAGE_DOWN,
        AddressKey::Tab => KrAddressKey_KR_ADDRESS_KEY_TAB,
        AddressKey::Escape => KrAddressKey_KR_ADDRESS_KEY_ESCAPE,
        AddressKey::DeleteMatch => KrAddressKey_KR_ADDRESS_KEY_DELETE_MATCH,
        AddressKey::Control => KrAddressKey_KR_ADDRESS_KEY_CONTROL,
        AddressKey::Backspace => KrAddressKey_KR_ADDRESS_KEY_BACKSPACE,
    }
}

fn dispatch_multi_page(
    host: &BrowserCallbacks,
    cx: &mut App,
    command: &MultiPageCommand,
) -> CoreResult {
    let base = || KrMultiPageCommand {
        struct_size: size_of::<KrMultiPageCommand>(),
        kind: 0,
        tab: 0,
        group: 0,
        revision: 0,
        edit: null(),
        members: null(),
        member_count: 0,
        member_size: 0,
        layout: 0,
        url: borrow_str(""),
    };

    match command {
        MultiPageCommand::NewSplit {
            tab,
            members,
            layout,
        } => {
            let mut packed = [KrSplitMember {
                struct_size: size_of::<KrSplitMember>(),
                tab: 0,
            }; MAX_SPLIT_MEMBERS];
            let mut count = 0usize;
            for member in members.iter().flatten() {
                let Some(slot) = packed.get_mut(count) else {
                    return Err(Error::new(
                        ErrorCode::InvalidArgument,
                        "too many split members",
                    ));
                };
                slot.tab = member.get();
                count += 1;
            }
            let payload = KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_NEW_SPLIT,
                tab: tab.get(),
                members: packed.as_ptr(),
                member_count: count,
                member_size: size_of::<KrSplitMember>(),
                layout: (*layout as u32).cast_signed(),
                ..base()
            };
            host.multi_page_command(cx, &payload)
        }
        MultiPageCommand::EditSplit {
            tab,
            group,
            revision,
            layout,
            edit,
        } => {
            let edit_payload = KrSplitEdit {
                struct_size: size_of::<KrSplitEdit>(),
                kind: KrSplitEditKind_KR_SPLIT_ACTIVATE,
                revision: *revision,
                tab: tab.get(),
                space: 0,
                index: 0,
                layout: (*layout as u32).cast_signed(),
                weight: 0.5,
                side: 0,
                target: 0,
            };
            let edit_payload = match edit {
                SplitEdit::Activate(target) => KrSplitEdit {
                    tab: target.get(),
                    ..edit_payload
                },
                SplitEdit::Layout(next_layout) => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_SET_LAYOUT,
                    layout: (*next_layout as u32).cast_signed(),
                    ..edit_payload
                },
                SplitEdit::Insert {
                    tab: insert_tab,
                    space,
                    index,
                } => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_INSERT,
                    tab: insert_tab.get(),
                    space: space.map_or(0, SpaceId::get),
                    index: *index,
                    ..edit_payload
                },
                SplitEdit::Detach(target) => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_DETACH,
                    tab: target.get(),
                    ..edit_payload
                },
                SplitEdit::Move {
                    tab: move_tab,
                    index,
                } => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_MOVE,
                    tab: move_tab.get(),
                    index: *index,
                    ..edit_payload
                },
                SplitEdit::Place {
                    tab: place_tab,
                    space,
                    target,
                    side,
                } => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_PLACE,
                    tab: place_tab.get(),
                    space: space.map_or(0, SpaceId::get),
                    side: *side as u32,
                    target: target.map_or(0, TabId::get),
                    ..edit_payload
                },
                SplitEdit::Resize { divider, weight } => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_RESIZE,
                    index: *divider,
                    weight: *weight,
                    ..edit_payload
                },
                SplitEdit::Unsplit => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_UNSPLIT,
                    ..edit_payload
                },
                SplitEdit::Workspace(space) => KrSplitEdit {
                    kind: KrSplitEditKind_KR_SPLIT_SET_WORKSPACE,
                    space: space.get(),
                    ..edit_payload
                },
            };
            let payload = KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_EDIT_SPLIT,
                tab: tab.get(),
                group: group.get(),
                revision: *revision,
                edit: &raw const edit_payload,
                ..base()
            };
            host.multi_page_command(cx, &payload)
        }
        MultiPageCommand::CloseGlance { tab } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_CLOSE_GLANCE,
                tab: tab.get(),
                ..base()
            },
        ),
        MultiPageCommand::ExpandGlance { tab } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_EXPAND_GLANCE,
                tab: tab.get(),
                ..base()
            },
        ),
        MultiPageCommand::SplitGlance { tab } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_SPLIT_GLANCE,
                tab: tab.get(),
                ..base()
            },
        ),
        MultiPageCommand::OpenGlance { tab, url } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_OPEN_GLANCE,
                tab: tab.get(),
                url: borrow_str(url),
                ..base()
            },
        ),
        MultiPageCommand::ChooseSplitLayout { group, revision } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_CHOOSE_SPLIT_LAYOUT,
                group: group.get(),
                revision: *revision,
                ..base()
            },
        ),
        MultiPageCommand::SetSplitLayout {
            group,
            revision,
            layout,
        } => host.multi_page_command(
            cx,
            &KrMultiPageCommand {
                kind: KrMultiPageCommandKind_KR_MULTI_PAGE_SET_SPLIT_LAYOUT,
                group: group.get(),
                revision: *revision,
                layout: (*layout as u32).cast_signed(),
                ..base()
            },
        ),
    }
}

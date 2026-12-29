//! Outbound Library callbacks: section visibility, row commands, history
//! queries, Boost switches, routing rules and the media on screen.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the Library"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrLibraryHistoryQuery, KrLibraryItemId, KrLibraryMediaView, KrRect, KrResult,
    KrResult_KR_OK, KrRoutingRule,
};
use kr_core::{
    core::ids::{LibraryItemId, SpaceId},
    model::{
        library::{LibraryCommand, LibrarySection},
        library_history::LibraryCapabilities,
        library_media::LibraryMediaView,
        routing::RoutingDraft,
    },
    state::store::LibraryHistoryQuery,
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str};

type VisibilityChanged = unsafe extern "C" fn(*mut c_void, u32, bool);
type Command = unsafe extern "C" fn(*mut c_void, u32, KrLibraryItemId, u32);
type SetQuery = unsafe extern "C" fn(*mut c_void, *const KrLibraryHistoryQuery) -> KrResult;
type LoadMore = unsafe extern "C" fn(*mut c_void, u64) -> KrResult;
type SetEnabled = unsafe extern "C" fn(*mut c_void, u32, KrLibraryItemId, bool) -> KrResult;
type SaveRule = unsafe extern "C" fn(*mut c_void, *const KrRoutingRule) -> KrResult;
type SetMediaView = unsafe extern "C" fn(*mut c_void, *const KrLibraryMediaView);

pub(super) struct LibraryCalls {
    visibility_changed: Option<VisibilityChanged>,
    command: Option<Command>,
    set_query: Option<SetQuery>,
    load_more: Option<LoadMore>,
    set_enabled: Option<SetEnabled>,
    save_rule: Option<SaveRule>,
    set_media_view: Option<SetMediaView>,
}

impl LibraryCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            visibility_changed: field!(record, KrBrowser, library_visibility_changed).flatten(),
            command: field!(record, KrBrowser, library_command).flatten(),
            set_query: field!(record, KrBrowser, set_library_history_query).flatten(),
            load_more: field!(record, KrBrowser, load_more_library_history).flatten(),
            set_enabled: field!(record, KrBrowser, set_library_item_enabled).flatten(),
            save_rule: field!(record, KrBrowser, save_routing_rule).flatten(),
            set_media_view: field!(record, KrBrowser, set_library_media_view).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// Optional Library operations, from the slots the browser filled in.
    pub(crate) fn library_capabilities(&self) -> LibraryCapabilities {
        LibraryCapabilities {
            history: self.library.set_query.is_some(),
            boosts: self.library.set_enabled.is_some(),
            move_spaces: self.move_space.is_some(),
            move_tabs: self.move_space_tab.is_some(),
            edit_spaces: self.can_edit_workspaces(),
            edit_themes: self.can_edit_workspace_theme(),
        }
    }

    pub(crate) fn library_visibility_changed(
        &self,
        cx: &mut App,
        section: LibrarySection,
        visible: bool,
    ) {
        if let Some(callback) = self.library.visibility_changed {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, section as u32, visible) };
            });
        }
    }

    pub(crate) fn library_command(
        &self,
        cx: &mut App,
        section: LibrarySection,
        item: Option<LibraryItemId>,
        command: LibraryCommand,
    ) {
        if let Some(callback) = self.library.command {
            let item = item.map_or(0, LibraryItemId::get);
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, section as u32, item, command as u32) };
            });
        }
    }

    pub(crate) fn set_library_history_query(
        &self,
        cx: &mut App,
        query: &LibraryHistoryQuery,
    ) -> bool {
        let Some(callback) = self.library.set_query else {
            return false;
        };
        let value = KrLibraryHistoryQuery {
            struct_size: size_of::<KrLibraryHistoryQuery>(),
            generation: query.generation,
            source: query.source as u32,
            sort: query.sort as u32,
            start_time_ms: query.range.start.unwrap_or(0),
            end_time_ms: query.range.end.unwrap_or(0),
            text: borrow_str(&query.text),
            site: borrow_str(&query.site),
        };
        let result = host_call(cx, || {
            // SAFETY: The record and its strings outlive this synchronous call into the live host.
            unsafe { callback(self.context, &raw const value) }
        });
        result == KrResult_KR_OK
    }

    pub(crate) fn load_more_library_history(&self, cx: &mut App, generation: u64) -> bool {
        let Some(callback) = self.library.load_more else {
            return false;
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, generation) }
        });
        result == KrResult_KR_OK
    }

    pub(crate) fn set_library_item_enabled(
        &self,
        cx: &mut App,
        section: LibrarySection,
        item: LibraryItemId,
        enabled: bool,
    ) -> bool {
        let Some(callback) = self.library.set_enabled else {
            return false;
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, section as u32, item.get(), enabled) }
        });
        result == KrResult_KR_OK
    }

    pub(crate) fn set_library_media_view(&self, cx: &mut App, view: &LibraryMediaView) {
        let Some(callback) = self.library.set_media_view else {
            return;
        };
        let items: Vec<KrLibraryItemId> = view.items.iter().map(|item| item.get()).collect();
        let place = view.player.map_or_default(|player| player.bounds);
        let value = KrLibraryMediaView {
            struct_size: size_of::<KrLibraryMediaView>(),
            items: items.as_ptr(),
            item_count: items.len(),
            item_pixels: view.item_pixels,
            preview: view.preview.map_or(0, LibraryItemId::get),
            preview_width: view.preview_pixels.0,
            preview_height: view.preview_pixels.1,
            player: KrRect {
                x: place.x,
                y: place.y,
                width: place.width,
                height: place.height,
            },
            player_radius: view.player.map_or(0.0, |player| player.radius),
            player_owner: view
                .player
                .map_or(std::ptr::null_mut(), |player| player.owner as *mut c_void),
        };
        host_call(cx, || {
            // SAFETY: The record and its items outlive this synchronous call into the live host.
            unsafe { callback(self.context, &raw const value) };
        });
    }

    pub(crate) fn save_routing_rule(&self, cx: &mut App, draft: &RoutingDraft) -> bool {
        let Some(callback) = self.library.save_rule else {
            return false;
        };
        let value = KrRoutingRule {
            struct_size: size_of::<KrRoutingRule>(),
            id: draft.id,
            revision: draft.revision,
            pattern: borrow_str(&draft.pattern),
            workspace: draft.workspace.map_or(0, SpaceId::get),
            match_: draft.match_kind as u32,
            enabled: draft.enabled,
            new_tabs_only: draft.new_tabs_only,
        };
        let result = host_call(cx, || {
            // SAFETY: The record and its pattern outlive this synchronous call into the live host.
            unsafe { callback(self.context, &raw const value) }
        });
        result == KrResult_KR_OK
    }
}

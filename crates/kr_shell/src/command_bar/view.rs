//! Command bar popup view: search/URL editor, backdrop, shadow, and results
//! (`command_bar.cpp:259-826`).

use std::{cell::Cell, num::NonZeroU32, ops::Range, rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, Entity,
    EntityInputHandler as _, FocusHandle, Focusable, KeyDownEvent, Pixels, Render, Role,
    SharedString, Subscription, WeakEntity, Window, canvas, div, px, rgba, size,
};
use kr_core::{
    core::{flags::Flags, geometry::Rect, ids::ActionId},
    model::{
        address::AddressSelection,
        address_key::{AddressKey, AddressKeyRoute, AddressModifier, route_address_key},
        appearance::MenuMaterialKind,
        navigation::Disposition,
    },
    presentation::{
        address::{CommandBarPlacement, present_command_bar},
        theme::present_theme,
    },
    state::store::AddressKeyAction,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, TextInput, TextInputPolicy,
    TextInputVariant,
    popup_shadow::{PopupShadowCache, PopupShadowDepth, PopupShadowSpec},
    tokens::search::OVERLAY,
};

use crate::{
    Browser, ShellSession, TextInputSurface,
    address::effects::{
        dispatch_address_effects, dispatch_focus_effects, dispatch_selection_effect,
    },
    chrome::popup_backdrop::{PopupBackdropHandle, PopupBackdropSpec, attach_popup_backdrop},
    host::forward_unhandled_root_key,
};

use super::{
    geometry::CommandBarGeometry,
    suggestion_list::{
        SuggestionListState, SuggestionRowSnapshot, render_suggestion_row,
        render_suggestion_viewport,
    },
};

/// Floating or address-attached command-bar popup view (`command_bar.cpp`).
pub(crate) struct CommandBarView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    input: Entity<TextInput>,
    surface_focus: FocusHandle,
    suggestions: SuggestionListState,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    backdrop_spec: Option<PopupBackdropSpec>,
    geometry: CommandBarGeometry,
    open_serial: u32,
    synced_edit_revision: u64,
    synced_open_serial: u32,
    syncing_editor: bool,
    hidden: bool,
    was_window_active: bool,
    published_text_input: bool,
    programmatic_close: Rc<Cell<bool>>,
    mic_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for CommandBarView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl CommandBarView {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        initial_geometry: CommandBarGeometry,
        open_serial: u32,
        programmatic_close: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface_focus = cx.focus_handle();
        let initial_label = kr_i18n::t!("address-address");
        let attached = initial_geometry.attached;

        let weak_self_change = cx.weak_entity();
        let input = cx.new(|cx| {
            let mut field = TextInput::new("command-bar-input", initial_label, cx);
            field.set_variant(TextInputVariant::Search { attached }, cx);
            field.set_policy(TextInputPolicy::search_or_command(), cx);
            field.on_change(move |text, _window, cx| {
                let Some(view) = weak_self_change.upgrade() else {
                    return;
                };
                if view.read(cx).syncing_editor {
                    return;
                }
                let owned = text.to_owned();
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| {
                        this.on_editor_changed(&owned, cx);
                    });
                });
            });
            field
        });

        let mut subscriptions = Vec::new();
        let input_focus = input.focus_handle(cx);
        subscriptions.push(cx.on_focus_in(&input_focus, window, |this, _window, cx| {
            this.set_address_focused(true, cx);
        }));
        subscriptions.push(
            cx.on_focus_out(&surface_focus, window, |this, _event, window, cx| {
                let focused_within = this.surface_focus.contains_focused(window, cx)
                    || this.input.focus_handle(cx).is_focused(window);
                if !focused_within {
                    this.set_address_focused(false, cx);
                }
            }),
        );
        subscriptions.push(cx.observe_window_bounds(window, |this, window, cx| {
            this.sync_backdrop_bounds(window);
            if !this.hidden {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_window_active = true;
                return;
            }
            if !this.hidden && this.was_window_active && !this.programmatic_close.get() {
                this.request_dismiss(cx);
            }
        }));

        window.set_anchored_popup_hit_bounds(Some(initial_geometry.local_card_bounds()));

        let (backdrop, backdrop_spec) =
            Self::build_backdrop(&session, &initial_geometry, window, cx);

        let mut view = Self {
            session,
            browser,
            input,
            surface_focus,
            suggestions: SuggestionListState::default(),
            backdrop,
            backdrop_spec,
            geometry: initial_geometry,
            open_serial,
            synced_edit_revision: 0,
            synced_open_serial: 0,
            syncing_editor: false,
            hidden: false,
            was_window_active: window.is_window_active(),
            published_text_input: false,
            programmatic_close,
            mic_bounds: Rc::new(Cell::new(None)),
            _subscriptions: subscriptions,
        };

        if let Some(handle) = view.backdrop.as_ref() {
            let weak_backdrop = cx.weak_entity();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak_backdrop.update(cx, |_, cx| cx.notify()));
            }));
        }

        // Sync initial text/selection and claim keyboard focus immediately on
        // the popup's first frame (`command_bar.cpp:508-516, 571-594`).
        view.sync_from_store(window, cx);
        input_focus.focus(window, cx);
        view.set_address_focused(true, cx);
        view
    }

    fn build_backdrop(
        session: &WeakEntity<ShellSession>,
        geometry: &CommandBarGeometry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (
        Option<Box<dyn PopupBackdropHandle>>,
        Option<PopupBackdropSpec>,
    ) {
        let Some(session_entity) = session.upgrade() else {
            return (None, None);
        };
        let guard = session_entity.read(cx);
        let store = guard.store();
        let bar = present_command_bar(
            store.command_bar(),
            store.navigation(),
            &guard.layout(),
            store.settings().appearance(),
            store.actions(),
        );
        if bar.address_only || !bar.menu_backdrop {
            return (None, None);
        }
        let theme_pres = present_theme(
            store.window(),
            store.settings().appearance(),
            store.workspaces(),
            guard.active_workspace_theme(),
        );
        let spec = PopupBackdropSpec {
            material: theme_pres.menu_material,
            corner_radius_dip: geometry.corner_radius_dip,
            border_thickness_dip: f32::from(OVERLAY.border_width),
            content_rect: geometry.backdrop_rect_px,
        };
        let handle = attach_popup_backdrop(window, spec, cx);
        (handle, Some(spec))
    }

    pub(crate) fn update_geometry(
        &mut self,
        geometry: CommandBarGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        window.resize(size(
            px(geometry.window_bounds.width),
            px(geometry.window_bounds.height),
        ));
        window.set_anchored_popup_hit_bounds(Some(geometry.local_card_bounds()));
        self.sync_backdrop_state(window, cx);
        cx.notify();
    }

    pub(crate) fn prepare_hidden(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.hidden = true;
        self.was_window_active = false;
        self.suggestions.reset();
        window.set_anchored_popup_hit_bounds(None);
        if self.published_text_input {
            self.published_text_input = false;
            if let Some(session_entity) = self.session.upgrade() {
                session_entity.update(cx, |session, cx| {
                    session.release_text_input(TextInputSurface::Popup, cx);
                });
            }
        }
    }

    pub(crate) fn prepare_show(
        &mut self,
        geometry: CommandBarGeometry,
        open_serial: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_hidden = self.hidden;
        let serial_changed = self.open_serial != open_serial;
        let attached_changed = self.geometry.attached != geometry.attached;
        self.hidden = false;
        self.was_window_active = false;
        self.open_serial = open_serial;
        self.geometry = geometry;
        window.set_anchored_popup_hit_bounds(Some(geometry.local_card_bounds()));
        if attached_changed {
            let attached = geometry.attached;
            self.input.update(cx, |field, cx| {
                field.set_variant(TextInputVariant::Search { attached }, cx);
            });
        }
        if was_hidden || serial_changed {
            self.suggestions.reset();
        }
        self.sync_from_store(window, cx);
        if was_hidden || serial_changed || !self.input.focus_handle(cx).is_focused(window) {
            self.input.focus_handle(cx).focus(window, cx);
            self.set_address_focused(true, cx);
        }
    }

    pub(crate) fn sync_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editor_from_store(window, cx);
        self.sync_backdrop_state(window, cx);
        if let Some(session_entity) = self.session.upgrade() {
            let (selected, count) = {
                let guard = session_entity.read(cx);
                let bar = guard.store().command_bar();
                (bar.selected(), bar.suggestions().len())
            };
            self.suggestions.sync_selection(selected, count);
        }
        cx.notify();
    }

    fn sync_backdrop_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (want_backdrop, material) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(
                store.command_bar(),
                store.navigation(),
                &guard.layout(),
                store.settings().appearance(),
                store.actions(),
            );
            let theme_pres = present_theme(
                store.window(),
                store.settings().appearance(),
                store.workspaces(),
                guard.active_workspace_theme(),
            );
            (
                !bar.address_only && bar.menu_backdrop,
                theme_pres.menu_material,
            )
        };

        let effective_material = if want_backdrop {
            material
        } else {
            MenuMaterialKind::Solid
        };

        let spec = PopupBackdropSpec {
            material: effective_material,
            corner_radius_dip: self.geometry.corner_radius_dip,
            border_thickness_dip: f32::from(OVERLAY.border_width),
            content_rect: self.geometry.backdrop_rect_px,
        };

        if let Some(handle) = self.backdrop.as_ref() {
            handle.set_content_rect(self.geometry.backdrop_rect_px, window.scale_factor());
            if self.backdrop_spec != Some(spec) {
                handle.set_spec(spec, cx);
                self.backdrop_spec = Some(spec);
            }
        } else if want_backdrop && let Some(handle) = attach_popup_backdrop(window, spec, cx) {
            let weak_backdrop = cx.weak_entity();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak_backdrop.update(cx, |_, cx| cx.notify()));
            }));
            self.backdrop = Some(handle);
            self.backdrop_spec = Some(spec);
        }
    }

    fn sync_backdrop_bounds(&self, window: &Window) {
        let Some(handle) = self.backdrop.as_ref() else {
            return;
        };
        let scale = window.scale_factor();
        let viewport = window.viewport_size();
        let insets = self.geometry.shadow_insets;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "scaled window pixel dimensions fit i32"
        )]
        let rect = crate::chrome::popup_backdrop::PopupBackdropRectPx {
            x_px: insets.left_px.cast_signed(),
            y_px: insets.top_px.cast_signed(),
            width_px: ((f32::from(viewport.width) * scale).round() as i32
                - (insets.left_px + insets.right_px).cast_signed())
            .max(1),
            height_px: ((f32::from(viewport.height) * scale).round() as i32
                - (insets.top_px + insets.bottom_px).cast_signed())
            .max(1),
        };
        handle.set_content_rect(rect, scale);
    }

    fn sync_editor_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (open_serial, edit_revision, text, selection, select_all, attached, placeholder) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(
                store.command_bar(),
                store.navigation(),
                &guard.layout(),
                store.settings().appearance(),
                store.actions(),
            );
            let floating_placeholder =
                !bar.address_only && bar.placement == CommandBarPlacement::Floating;
            let placeholder = if floating_placeholder {
                kr_i18n::t!("navigation-command-launcher")
            } else {
                kr_i18n::t!("address-address")
            };
            (
                bar.open_serial,
                bar.edit_revision,
                bar.text.to_owned(),
                bar.selection,
                bar.select_all,
                self.geometry.attached,
                placeholder,
            )
        };

        let needs_text_sync =
            self.synced_open_serial != open_serial || self.synced_edit_revision != edit_revision;
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });

        self.syncing_editor = true;
        self.input.update(cx, |field, cx| {
            field.set_variant(TextInputVariant::Search { attached }, cx);
            field.set_placeholder(placeholder, cx);
            if needs_text_sync && !composing {
                if field.value() != text {
                    field.set_value_notifying(text, window, cx);
                }
                if select_all {
                    field.select_all(Some(window), cx);
                } else {
                    let start = selection.start as usize;
                    let end = (selection.end as usize).max(start);
                    field.set_selected_text_range(start..end, window, cx);
                }
            }
        });
        self.syncing_editor = false;

        if needs_text_sync && !composing {
            self.synced_open_serial = open_serial;
            self.synced_edit_revision = edit_revision;
        }
    }

    fn on_editor_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.syncing_editor {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let selection_utf16 = self.input.read(cx).selection_utf16();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "single-line command bar length fits u32 UTF-16 code units"
        )]
        let selection = AddressSelection {
            start: selection_utf16.start as u32,
            end: selection_utf16.end as u32,
            composing: false,
        };
        let supports_snapshots = self.browser.supports_suggestion_snapshots();
        let owned = text.to_owned();
        session_entity.update(cx, |session, cx| {
            let effects = session
                .store_mut()
                .edit_address(owned, selection, supports_snapshots);
            self.synced_edit_revision = session.store().command_bar().edit_revision;
            session.apply_address_changes(effects.changes, cx);
            dispatch_address_effects(session, effects, cx);
        });
    }

    fn set_address_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        self.published_text_input = focused;
        session_entity.update(cx, |session, cx| {
            let effects = session.store_mut().set_address_focused(focused);
            session.apply_address_changes(effects.changes, cx);
            dispatch_focus_effects(session, effects, cx);
            if focused {
                session.publish_text_input(Some(TextInputSurface::Popup), cx);
            } else {
                session.release_text_input(TextInputSurface::Popup, cx);
            }
        });
    }

    fn request_dismiss(&self, cx: &mut App) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        session_entity.update(cx, |session, cx| {
            let effects = session.store_mut().dismiss_address();
            session.apply_address_changes(effects.changes, cx);
            dispatch_address_effects(session, effects, cx);
        });
    }

    fn request_focus_page(&self, cx: &mut App) {
        // Matches `command_bar.cpp:446-447` → `Shell::OnFocusPageRequested`
        // (`shell.cpp:1012-1015`): close the editor and return focus to the page.
        self.request_dismiss(cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.focus_page(cx);
        });
    }

    fn accept_command(&self, disposition: Disposition, cx: &mut App) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let supports_snapshots = self.browser.supports_suggestion_snapshots();
        session_entity.update(cx, |session, cx| {
            let effects = session
                .store_mut()
                .accept_command(disposition, supports_snapshots);
            session.apply_address_changes(effects.changes, cx);
            dispatch_address_effects(session, effects, cx);
        });
    }

    fn choose_suggestion(&self, index: usize, disposition: Disposition, cx: &mut App) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let supports_snapshots = self.browser.supports_suggestion_snapshots();
        session_entity.update(cx, |session, cx| {
            let effects =
                session
                    .store_mut()
                    .choose_suggestion(index, disposition, supports_snapshots);
            session.apply_address_changes(effects.changes, cx);
            dispatch_address_effects(session, effects, cx);
        });
    }

    fn remove_suggestion(
        &mut self,
        request: NonZeroU32,
        generation: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if !self
            .suggestions
            .take_matching_remove_press(index, request, generation)
        {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let supports_snapshots = self.browser.supports_suggestion_snapshots();
        let target = {
            let guard = session_entity.read(cx);
            guard
                .store()
                .delete_suggestion(request, generation, index, supports_snapshots)
        };
        let Some(target) = target else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.delete_suggestion(target.request, target.generation, target.index, cx);
        });
    }

    fn invoke_microphone(&self, action_id: ActionId, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let anchor_offset = self.geometry.card_bounds;
        let bounds = self.mic_bounds.get().map_or(anchor_offset, |local| Rect {
            x: anchor_offset.x + f32::from(local.origin.x),
            y: anchor_offset.y + f32::from(local.origin.y),
            width: f32::from(local.size.width),
            height: f32::from(local.size.height),
        });
        // Flush any uncommitted text state before triggering dictation
        // (`command_bar.cpp:313-318`).
        let text = self.input.read(cx).value().to_owned();
        let supports_snapshots = self.browser.supports_suggestion_snapshots();
        session_entity.update(cx, |session, cx| {
            if session.store().command_bar().text != text {
                let effects = session
                    .store_mut()
                    .set_command_text(&text, supports_snapshots);
                session.apply_address_changes(effects.changes, cx);
                dispatch_address_effects(session, effects, cx);
            }
        });
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.invoke_action(action_id, bounds, cx);
        });
    }

    fn handle_address_key(
        &self,
        key: AddressKey,
        modifiers: Flags<AddressModifier>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(session_entity) = self.session.upgrade() else {
            return false;
        };
        let action = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(
                store.command_bar(),
                store.navigation(),
                &guard.layout(),
                store.settings().appearance(),
                store.actions(),
            );
            store.address_key_action(key, modifiers, bar.listening)
        };
        match action {
            AddressKeyAction::None => false,
            AddressKeyAction::StopDictation => {
                let browser = Rc::clone(&self.browser);
                cx.defer(move |cx| {
                    browser.stop_dictation(cx);
                });
                true
            }
            AddressKeyAction::ForwardToBrowser => {
                self.browser.forward_address_key(key, modifiers, cx)
            }
        }
    }

    fn on_preview_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        if composing {
            return;
        }
        let mods = event.keystroke.modifiers;
        let mut address_mods = Flags::<AddressModifier>::default();
        address_mods.set(AddressModifier::Shift, mods.shift);
        address_mods.set(AddressModifier::Control, mods.control);

        match event.keystroke.key.as_str() {
            "enter" => {
                let disposition = if mods.alt || (mods.control && mods.shift) {
                    Disposition::NewTab
                } else if mods.shift {
                    Disposition::NewWindow
                } else {
                    Disposition::CurrentTab
                };
                let _ = self
                    .browser
                    .forward_address_key(AddressKey::Control, address_mods, cx);
                self.accept_command(disposition, cx);
                cx.stop_propagation();
            }
            "escape" => {
                if window.is_window_active() {
                    self.was_window_active = true;
                }
                if !self.handle_address_key(AddressKey::Escape, address_mods, cx) {
                    self.request_focus_page(cx);
                }
                cx.stop_propagation();
            }
            "down" | "up" if !mods.alt => {
                let key = if event.keystroke.key == "down" {
                    AddressKey::Down
                } else {
                    AddressKey::Up
                };
                if route_address_key(key, address_mods) != AddressKeyRoute::Address {
                    return;
                }
                if !self.handle_address_key(key, address_mods, cx)
                    && let Some(session_entity) = self.session.upgrade()
                {
                    let delta = if key == AddressKey::Down { 1 } else { -1 };
                    let supports_snapshots = self.browser.supports_suggestion_snapshots();
                    session_entity.update(cx, |session, cx| {
                        let eff = session
                            .store_mut()
                            .move_command_selection(delta, supports_snapshots);
                        dispatch_selection_effect(session, eff, cx);
                        session.apply_address_changes(eff.changes, cx);
                    });
                }
                cx.stop_propagation();
            }
            "pagedown" | "pageup" if !mods.alt => {
                let key = if event.keystroke.key == "pagedown" {
                    AddressKey::PageDown
                } else {
                    AddressKey::PageUp
                };
                if route_address_key(key, address_mods) != AddressKeyRoute::Address {
                    return;
                }
                let _ = self.handle_address_key(key, address_mods, cx);
                cx.stop_propagation();
            }
            "tab" if !mods.alt => {
                if route_address_key(AddressKey::Tab, address_mods) != AddressKeyRoute::Address {
                    return;
                }
                let _ = self.handle_address_key(AddressKey::Tab, address_mods, cx);
                cx.stop_propagation();
            }
            "delete" if mods.shift && !mods.alt => {
                if route_address_key(AddressKey::DeleteMatch, address_mods)
                    != AddressKeyRoute::Address
                {
                    return;
                }
                let _ = self.handle_address_key(AddressKey::DeleteMatch, address_mods, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn on_unhandled_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let input_focused = self.input.focus_handle(cx).is_focused(window);
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        let host = Rc::clone(session_entity.read(cx).host());
        forward_unhandled_root_key(&*host, event, input_focused, composing, cx);
    }

    fn render_suggestions_range(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(session_entity) = self.session.upgrade() else {
            return Vec::new();
        };
        let can_remove = self.browser.supports_suggestion_snapshots();
        let snapshots: Vec<SuggestionRowSnapshot> = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(
                store.command_bar(),
                store.navigation(),
                &guard.layout(),
                store.settings().appearance(),
                store.actions(),
            );
            self.suggestions.images.reconcile(store.images());
            let count = bar.suggestions.len();
            let hovered_row = self.suggestions.hovered_row;
            let mut rows = Vec::with_capacity(range.len());

            for index in range {
                let Some(row) = bar.suggestions.get(index) else {
                    continue;
                };
                let bitmap = row
                    .icon
                    .and_then(|icon_id| self.suggestions.images.resolve(icon_id, store.images()));
                rows.push(SuggestionRowSnapshot {
                    index,
                    count,
                    row: row.clone(),
                    selected: bar.selected == Some(index),
                    hovered: hovered_row == Some(index),
                    request: bar.suggestion_request,
                    generation: bar.suggestion_generation,
                    bitmap,
                    can_remove,
                });
            }
            rows
        };

        let mut out = Vec::with_capacity(snapshots.len());
        for snap in &snapshots {
            out.push(render_suggestion_row(
                snap,
                cx,
                |this, idx, is_hovered, cx| {
                    if this.suggestions.set_hovered(idx, is_hovered) {
                        cx.notify();
                    }
                },
                |this, idx, disposition, cx| {
                    this.choose_suggestion(idx, disposition, cx);
                },
                |this, idx, req, generation| {
                    this.suggestions.set_pressed_remove(idx, req, generation);
                },
                |this, req, generation, idx, cx| {
                    this.remove_suggestion(req, generation, idx, cx);
                },
            ));
        }

        out
    }
}

impl Render for CommandBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session_entity) = self.session.upgrade() else {
            return div().into_any_element();
        };

        let theme = cx.theme().clone();
        let expects_backdrop = self
            .backdrop
            .as_ref()
            .is_some_and(|handle| handle.expects_backdrop(cx));

        let weak_self = cx.weak_entity();
        let shadow_grid = if self.geometry.show_shadows {
            let spec = PopupShadowSpec {
                depth: PopupShadowDepth::Medium { tier: 0 },
                corner_radius_dip: self.geometry.corner_radius_dip,
                appearance: theme.appearance,
                scale_factor: window.scale_factor(),
            };
            PopupShadowCache::get_or_request(spec, cx, move |cx| {
                drop(weak_self.update(cx, |_, cx| cx.notify()));
            })
        } else {
            None
        };

        let (menu_backdrop, address_only, suggestion_count, microphone) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(
                store.command_bar(),
                store.navigation(),
                &guard.layout(),
                store.settings().appearance(),
                store.actions(),
            );
            let mic = if bar.address_only {
                None
            } else {
                bar.microphone
                    .map(|m| (m.id, m.label.to_owned(), m.enabled, m.active))
            };
            let count = if bar.address_only {
                0
            } else {
                bar.suggestions.len()
            };
            (bar.menu_backdrop, bar.address_only, count, mic)
        };

        let has_results = suggestion_count > 0 && self.geometry.bounded_results_dip > 0.0;
        let results_element = if has_results {
            let scroll_handle = self.suggestions.scroll_handle.clone();
            render_suggestion_viewport(
                suggestion_count,
                self.geometry.bounded_results_dip,
                &scroll_handle,
                Self::render_suggestions_range,
                cx,
            )
        } else {
            div().into_any_element()
        };

        let transparent = rgba(0x0000_0000);
        let use_menu_palette = !address_only && menu_backdrop;
        let card_bg = if use_menu_palette && expects_backdrop {
            transparent
        } else if use_menu_palette {
            theme.menu.background
        } else {
            theme.search.background
        };
        let card_border = if use_menu_palette {
            theme.menu.border
        } else {
            theme.search.border
        };
        let radius = px(self.geometry.corner_radius_dip);
        let input_margin = if self.geometry.attached {
            px(0.0)
        } else {
            OVERLAY.input_margin
        };

        let mut input_row = div()
            .w_full()
            .min_h(px(self.geometry.input_height_dip))
            .px(input_margin)
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .mr(OVERLAY.icon_gap)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        IconView::new(Icon::Role(IconRole::Search))
                            .size(theme.spacing.icon_size)
                            .color(theme.search.text)
                            .surface(IconSurface::Menu),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(self.geometry.input_height_dip))
                    .child(self.input.clone()),
            );

        if let Some((mic_id, mic_label, mic_enabled, mic_active)) = microphone {
            let mic_bounds_slot = Rc::clone(&self.mic_bounds);
            let mic_probe = canvas(
                move |bounds, _, _| {
                    mic_bounds_slot.set(Some(bounds));
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0();
            let mic_bg = if mic_active {
                theme.palette.button_pressed
            } else {
                transparent
            };
            input_row = input_row.child(
                div()
                    .id("command-bar-microphone")
                    .role(Role::Button)
                    .aria_label(SharedString::from(mic_label))
                    .relative()
                    .w(theme.spacing.button_size)
                    .h(theme.spacing.button_size)
                    .rounded(theme.resolve_radius(theme.radii.button))
                    .bg(mic_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .when(mic_enabled, |btn| {
                        btn.hover(|s| s.bg(theme.palette.button_hover))
                            .active(|s| s.bg(theme.palette.button_pressed))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.invoke_microphone(mic_id, cx);
                                cx.stop_propagation();
                            }))
                    })
                    .child(mic_probe)
                    .child(
                        IconView::new(Icon::Role(IconRole::Microphone))
                            .size(theme.spacing.icon_size)
                            .color(theme.search.text)
                            .enabled(mic_enabled)
                            .surface(IconSurface::Menu),
                    ),
            );
        }

        let mut inner = div()
            .id("command-bar-content")
            .w_full()
            .flex()
            .flex_col()
            .child(input_row);

        if has_results {
            inner = inner
                .child(
                    div()
                        .h(theme.spacing.separator_thickness)
                        .mx(OVERLAY.results_padding)
                        .mb(OVERLAY.separator_gap)
                        .bg(theme.palette.separator),
                )
                .child(results_element);
        }

        let animate_fade = !self.hidden
            && theme.motion.enabled
            && !theme.system.high_contrast
            && theme.motion.fast_ms > 0.0;
        let fade_duration = Duration::from_secs_f32((theme.motion.fast_ms / 1000.0).max(0.01));
        let inner_animated: AnyElement = if animate_fade {
            inner
                .with_animation(
                    gpui::ElementId::Name(format!("command-bar-fade-{}", self.open_serial).into()),
                    Animation::new(fade_duration),
                    Styled::opacity,
                )
                .into_any_element()
        } else {
            inner.into_any_element()
        };

        let card = div()
            .id("command-bar-card")
            .relative()
            .w(px(self.geometry.card_bounds.width))
            .h(px(self.geometry.card_bounds.height))
            .max_h(px(self.geometry.card_bounds.height))
            .rounded(radius)
            .overflow_hidden()
            .bg(card_bg)
            .border(OVERLAY.border_width)
            .border_color(card_border)
            .child(inner_animated);

        let insets = self.geometry.shadow_insets;

        div()
            .id("command-bar-popup-root")
            .track_focus(&self.surface_focus)
            .capture_key_down(cx.listener(Self::on_preview_key_down))
            .on_key_down(cx.listener(Self::on_unhandled_key_down))
            .relative()
            .size_full()
            .pl(insets.left_dip())
            .pt(insets.top_dip())
            .pr(insets.right_dip())
            .pb(insets.bottom_dip())
            .when_some(shadow_grid.as_ref(), |root, grid| {
                root.child(div().absolute().inset_0().child(grid.render_layer()))
            })
            .child(card)
            .into_any_element()
    }
}

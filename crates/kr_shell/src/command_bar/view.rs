//! Command bar popup view: search/URL editor, backdrop, shadow, and results
//! (`command_bar.cpp:259-826`).

mod chat;
mod leading_icon;
mod menus;

use std::{cell::Cell, num::NonZeroU32, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, EntityInputHandler as _, FocusHandle, Focusable,
    KeyDownEvent, Pixels, Render, Subscription, WeakEntity, Window, div, point, px, rgba, size,
};
use kr_core::{
    core::flags::Flags,
    model::{
        address::AddressSelection,
        address_key::{AddressKey, AddressKeyRoute, AddressModifier, route_address_key},
        appearance::MenuMaterialKind,
        glass::GlassRole,
        navigation::Disposition,
        suggestions::Suggestion,
    },
    presentation::{
        address::{CommandBarPlacement, present_command_bar},
        theme::present_theme,
    },
    state::{command_bar::BarMode, store::AddressKeyAction},
};
use kr_ui::{
    ActiveTheme as _, TextInput, TextInputPolicy, TextInputVariant,
    popup_shadow::{PopupShadowCache, PopupShadowDepth, PopupShadowSpec},
    tokens::search::OVERLAY,
    voice_glow::VoiceGlowPlacement,
};

use crate::chrome::content_fade::ContentFade;
use crate::{
    Browser, ShellSession, TextInputSurface,
    address::effects::{
        dispatch_address_effects, dispatch_focus_effects, dispatch_selection_effect,
    },
    chrome::popup_backdrop::{PopupBackdropHandle, PopupBackdropSpec, attach_popup_backdrop},
    host::forward_unhandled_root_key,
};

use super::{
    bar_menu::BarMenu,
    chat_frame::input_margin,
    edge_shimmer::EdgeShimmer,
    geometry::{CommandBarGeometry, result_count},
    launcher_motion::{self, LauncherMotion},
    microphone::Microphone,
    suggestion_list::{
        SuggestionListState, SuggestionRowSnapshot, placeholder_content, pulse, render_leaving_row,
        render_placeholder_row, render_suggestion_row, render_suggestion_viewport,
        suggestion_content,
    },
    suggestion_motion::Before,
    voice_glow::{VoiceGlow, VoiceGlowRequest},
};
use chat::ChatBar;
use leading_icon::LeadingIcon;

/// Floating or address-attached command-bar popup view (`command_bar.cpp`).
pub(crate) struct CommandBarView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    input: Entity<TextInput>,
    clipboard_link: Option<Rc<str>>,
    clipboard_selected: bool,
    surface_focus: FocusHandle,
    suggestions: SuggestionListState,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    backdrop_spec: Option<PopupBackdropSpec>,
    geometry: CommandBarGeometry,
    native_height: f32,
    suggestion_tick: bool,
    open_serial: u32,
    motion: ContentFade,
    launcher_motion: LauncherMotion,
    edge_shimmer: EdgeShimmer,
    voice_glow: VoiceGlow,
    menu: Option<BarMenu>,
    chat: ChatBar,
    /// Where the button that opens the engine menu is in the window.
    engine_button: Rc<Cell<Bounds<Pixels>>>,
    synced_edit_revision: u64,
    /// The browser's text likewise syncs on its own, and gives way to an empty
    /// field while the copied link is highlighted.
    synced_browser_edit: (u64, bool),
    /// Dictated text leaves the edit revision alone, so it syncs on its own.
    synced_voice_serial: u32,
    synced_open_serial: u32,
    syncing_editor: bool,
    hidden: bool,
    was_window_active: bool,
    /// The opening and the edit the last Escape was pressed at.
    escaped_at: Option<(u32, u64)>,
    published_text_input: bool,
    programmatic_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for CommandBarView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field().focus_handle(cx)
    }
}

impl CommandBarView {
    #[expect(
        clippy::too_many_arguments,
        reason = "initial snapshot includes the local clipboard result"
    )]
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        initial_geometry: CommandBarGeometry,
        open_serial: u32,
        programmatic_close: Rc<Cell<bool>>,
        clipboard_link: Option<Rc<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface_focus = cx.focus_handle();
        let initial_label = kr_i18n::t!("address-address");
        let attached = initial_geometry.attached;

        let weak_self_change = cx.weak_entity();
        let input = cx.new(|cx| {
            let mut field = TextInput::new("command-bar-input", initial_label, cx);
            field.set_variant(TextInputVariant::CommandBar { attached }, cx);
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
        crate::chrome::text_menu::install(window, session.clone(), cx);
        let input_focus = input.focus_handle(cx);
        subscriptions.push(cx.on_focus_in(&input_focus, window, |this, _window, cx| {
            this.set_address_focused(true, cx);
        }));
        subscriptions.push(
            cx.on_focus_out(&surface_focus, window, |this, _event, window, cx| {
                let focused_within = this.surface_focus.contains_focused(window, cx)
                    || this.field().focus_handle(cx).is_focused(window);
                if !focused_within {
                    this.set_address_focused(false, cx);
                }
            }),
        );
        subscriptions.push(cx.observe(&input, |this, _, cx| {
            this.report_moved_caret(cx);
        }));
        subscriptions.push(
            cx.observe_global_in::<kr_ui::Theme>(window, |this, window, cx| {
                if !cx.theme().animations_enabled(cx) {
                    this.motion.stop(window);
                    this.launcher_motion.stop(this.backdrop.as_deref());
                    this.edge_shimmer.stop(window);
                }
                this.sync_voice_glow(window, cx);
                if !this.hidden {
                    cx.notify();
                }
            }),
        );
        subscriptions.push(cx.observe_window_bounds(window, |this, window, cx| {
            this.sync_backdrop_bounds(window);
            this.edge_shimmer.place(this.geometry, window, cx);
            if !this.hidden {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_window_active = true;
                return;
            }
            if !this.hidden
                && this.was_window_active
                && !this.programmatic_close.get()
                && this.menu.is_none()
                && !kr_ui::text_menu::is_open_for(
                    window.window_handle().window_id(),
                    this.field().entity_id(),
                    cx,
                )
            {
                this.request_dismiss(cx);
            }
        }));

        window.set_anchored_popup_hit_bounds(Some(initial_geometry.local_card_bounds()));

        let (backdrop, backdrop_spec) =
            Self::build_backdrop(&session, &initial_geometry, window, cx);

        let motion = ContentFade::new(window);
        let mut view = Self {
            session,
            browser,
            input,
            clipboard_selected: clipboard_link.is_some(),
            clipboard_link,
            surface_focus,
            suggestions: SuggestionListState::default(),
            backdrop,
            backdrop_spec,
            geometry: initial_geometry,
            native_height: initial_geometry.window_bounds.height,
            suggestion_tick: false,
            open_serial,
            motion,
            launcher_motion: LauncherMotion::default(),
            edge_shimmer: EdgeShimmer::default(),
            voice_glow: VoiceGlow::default(),
            menu: None,
            chat: ChatBar::default(),
            engine_button: Rc::default(),
            synced_edit_revision: 0,
            synced_browser_edit: (0, false),
            synced_voice_serial: 0,
            synced_open_serial: 0,
            syncing_editor: false,
            hidden: true,
            was_window_active: false,
            escaped_at: None,
            published_text_input: false,
            programmatic_close,
            _subscriptions: subscriptions,
        };

        if let Some(handle) = view.backdrop.as_ref() {
            let weak_backdrop = cx.weak_entity();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak_backdrop.update(cx, |_, cx| cx.notify()));
            }));
        }

        // Prepare initial text without transferring focus before the host
        // validates the pending open (`command_bar.cpp:508-516, 571-594`).
        view.sync_editor_from_store(window, cx);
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
        let bar = present_command_bar(store, &guard.layout());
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
            glass: GlassRole::Search,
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
        let width_changed = (self.geometry.window_bounds.width - geometry.window_bounds.width)
            .abs()
            >= f32::EPSILON;
        self.geometry = geometry;
        // Expand to fit the destination once. On a shrink, keep enough
        // native space to show the outgoing card until the spring settles.
        if width_changed || geometry.window_bounds.height > self.native_height {
            self.resize_native(
                geometry.window_bounds.height.max(self.native_height),
                window,
            );
        }
        self.sync_backdrop_state(window, cx);
        self.edge_shimmer.place(geometry, window, cx);
        cx.notify();
    }

    pub(crate) fn prepare_hidden(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.hidden = true;
        self.motion.stop(window);
        self.launcher_motion.stop(self.backdrop.as_deref());
        self.edge_shimmer.stop(window);
        self.voice_glow.stop();
        crate::chrome::tooltip::tooltip_dismiss(cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        self.close_menu(cx);
        self.clipboard_link = None;
        self.clipboard_selected = false;
        self.was_window_active = false;
        self.suggestions.reset();
        self.suggestion_tick = false;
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
        clipboard_link: Option<Rc<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_hidden = self.hidden;
        let serial_changed = self.open_serial != open_serial;
        let attached_changed = self.geometry.attached != geometry.attached;
        self.hidden = false;
        if was_hidden || serial_changed {
            self.was_window_active = false;
            self.chat.reset();
            self.close_menu(cx);
        }
        self.open_serial = open_serial;
        self.geometry = geometry;
        self.native_height = geometry.window_bounds.height;
        window.set_anchored_popup_hit_bounds(Some(geometry.local_card_bounds()));
        if attached_changed {
            let attached = geometry.attached;
            self.input.update(cx, |field, cx| {
                field.set_variant(TextInputVariant::CommandBar { attached }, cx);
            });
        }
        if was_hidden || serial_changed {
            self.suggestions.reset();
            self.clipboard_selected = clipboard_link.is_some();
        }
        self.clipboard_link = clipboard_link;
        self.sync_from_store(window, cx);
        if was_hidden || serial_changed || attached_changed {
            self.start_entry(window, cx);
            self.start_edge_shimmer(window, cx);
        }
        if was_hidden || serial_changed {
            self.field().focus_handle(cx).focus(window, cx);
            self.set_address_focused(true, cx);
        }
    }

    /// Adds the row for a copied link to a bar that is already on screen.
    pub(super) fn offer_link(&mut self, link: Rc<str>, selected: bool) {
        self.clipboard_link = Some(link);
        self.clipboard_selected = selected;
    }

    fn start_entry(&mut self, window: &Window, cx: &App) {
        self.launcher_motion.stop(self.backdrop.as_deref());
        self.motion.stop(window);
        if self.geometry.in_page {
            // The page has shown the same bar in the same place.
            return;
        }
        if !self.geometry.floating()
            || !self.launcher_motion.start(
                self.geometry.local_card_bounds(),
                self.backdrop.as_deref(),
                cx,
            )
        {
            self.motion.start(window, cx);
        }
    }

    pub(super) fn play_launcher_exit(&self, window: &Window, cx: &App) {
        if !self.geometry.floating() {
            return;
        }
        let mut card = self.geometry.local_card_bounds();
        card.size.height = px(self.visible_height());
        let material = self
            .backdrop_spec
            .map_or(MenuMaterialKind::Solid, |spec| spec.material);
        launcher_motion::play_exit(window, card, material, self.backdrop.as_deref(), cx);
    }

    pub(super) fn prepare_launcher_exit(&self, window: &Window, cx: &mut App) {
        if self.geometry.floating() && cx.theme().animations_enabled(cx) {
            window.defer(cx, |window, _| {
                if window.is_visible() {
                    window.prepare_anchored_popup_exit();
                }
            });
        }
    }

    pub(crate) fn sync_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editor_from_store(window, cx);
        self.sync_chat(window, cx);
        self.sync_backdrop_state(window, cx);
        if let Some(session_entity) = self.session.upgrade() {
            let guard = session_entity.read(cx);
            let bar = guard.store().command_bar();
            let count = bar.suggestions().len();
            let selected = bar.selected();
            let clipboard = self.clipboard_link.is_some() && bar.nothing_typed();
            let theme = cx.theme();
            let animate = theme.animations_enabled(cx) && !self.geometry.address_only;
            let now = Instant::now();
            self.suggestions.sync_rows(bar, clipboard);
            self.suggestions
                .motion
                .update_rows(bar, clipboard, now, theme, animate);
            let baseline = self.geometry.input_height_dip + 2.0 * f32::from(OVERLAY.border_width);
            self.suggestions.motion.set_height(
                (self.geometry.card_bounds.height - baseline).max(0.0),
                animate,
            );
            let prefix = usize::from(clipboard);
            let list_selection = if clipboard && self.clipboard_selected {
                Some(0)
            } else {
                selected.map(|index| index + prefix)
            };
            self.suggestions
                .sync_selection(list_selection, count + prefix);
            if !self.suggestions.motion.height_running()
                && (self.native_height - self.geometry.window_bounds.height).abs() >= f32::EPSILON
            {
                self.resize_native(self.geometry.window_bounds.height, window);
            }
            self.sync_suggestion_card(window);
            self.queue_suggestion_frame(window, cx);
        }
        if !self.edge_shimmer_enabled(cx) {
            self.edge_shimmer.stop(window);
        }
        self.sync_voice_glow(window, cx);
        cx.notify();
    }

    fn resize_native(&mut self, height: f32, window: &mut Window) {
        self.native_height = height;
        window.resize(size(px(self.geometry.window_bounds.width), px(height)));
    }

    fn visible_height(&self) -> f32 {
        if self.geometry.address_only {
            return self.geometry.card_bounds.height;
        }
        let baseline = self.geometry.input_height_dip + 2.0 * f32::from(OVERLAY.border_width);
        let available = self.native_height
            - f32::from(self.geometry.top_inset() + self.geometry.shadow_insets.bottom_dip());
        (baseline + self.suggestions.motion.height().max(0.0)).min(available)
    }

    fn sync_suggestion_card(&mut self, window: &Window) {
        if self.hidden {
            return;
        }
        let mut bounds = self.geometry.local_card_bounds();
        bounds.size.height = px(self.visible_height());
        window.set_anchored_popup_hit_bounds(Some(bounds));
        self.sync_backdrop_bounds(window);
        self.voice_glow.place(self.voice_glow_placement(window));
    }

    pub(super) const fn voice_glow_mut(&mut self) -> &mut VoiceGlow {
        &mut self.voice_glow
    }

    /// The bar inside its border, which clips the light.
    fn voice_glow_placement(&self, window: &Window) -> VoiceGlowPlacement {
        let mut card = self.geometry.local_card_bounds();
        card.size.height = px(self.visible_height());
        VoiceGlowPlacement {
            bounds: card.dilate(-OVERLAY.border_width),
            radius: (px(self.geometry.corner_radius_dip) - OVERLAY.border_width).max(px(0.0)),
            scale: window.scale_factor(),
        }
    }

    fn sync_voice_glow(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let session = session_entity.read(cx);
        let store = session.store();
        let bar = present_command_bar(store, &session.layout());
        if self.hidden || !bar.show_glow {
            self.voice_glow.stop();
            return;
        }
        let theme = cx.theme();
        let request = VoiceGlowRequest {
            listening: bar.listening && !bar.address_only,
            animated: theme.animations_enabled(cx),
            serial: bar.voice_serial,
            level: bar.voice_level,
            layered: self.motion.surface().is_some(),
            placement: self.voice_glow_placement(window),
            theme: theme.voice_glow,
        };
        self.voice_glow.sync(&request, window, cx);
    }

    fn queue_suggestion_frame(&mut self, window: &Window, cx: &Context<Self>) {
        let running = self.suggestions.motion.height_running()
            || self.suggestions.motion.rows_running(Instant::now());
        if self.hidden || !running || self.suggestion_tick {
            return;
        }
        self.suggestion_tick = true;
        let open_serial = self.open_serial;
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            drop(weak.update(cx, |this, cx| {
                if this.hidden || this.open_serial != open_serial {
                    return;
                }
                this.suggestion_tick = false;
                let animate = cx.theme().animations_enabled(cx);
                this.suggestions
                    .motion
                    .advance_height(Instant::now(), animate);
                if !animate {
                    this.suggestions.motion.settle_rows();
                }
                if !this.suggestions.motion.height_running()
                    && (this.native_height - this.geometry.window_bounds.height).abs()
                        >= f32::EPSILON
                {
                    this.resize_native(this.geometry.window_bounds.height, window);
                }
                this.sync_suggestion_card(window);
                this.queue_suggestion_frame(window, cx);
                cx.notify();
            }));
        });
    }

    fn edge_shimmer_enabled(&self, cx: &App) -> bool {
        !self.hidden
            && cx.theme().animations_enabled(cx)
            && self.session.upgrade().is_some_and(|session| {
                let session = session.read(cx);
                let store = session.store();
                present_command_bar(store, &session.layout()).show_glow
            })
    }

    fn start_edge_shimmer(&mut self, window: &Window, cx: &Context<Self>) {
        self.edge_shimmer.stop(window);
        if self.edge_shimmer_enabled(cx) {
            self.edge_shimmer
                .start(self.motion.surface(), self.geometry, window, cx);
        }
    }

    pub(super) fn advance_edge_shimmer(
        &mut self,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edge_shimmer
            .advance(generation, self.geometry, window, cx);
    }

    fn sync_backdrop_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (want_backdrop, material) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(store, &guard.layout());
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
            glass: GlassRole::Search,
            corner_radius_dip: self.geometry.corner_radius_dip,
            border_thickness_dip: f32::from(OVERLAY.border_width),
            content_rect: self.suggestion_backdrop_rect(window),
        };

        if let Some(handle) = self.backdrop.as_ref() {
            handle.set_content_rect(spec.content_rect, window.scale_factor());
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
        if let Some(handle) = self.backdrop.as_ref() {
            handle.set_content_rect(self.suggestion_backdrop_rect(window), window.scale_factor());
        }
    }

    fn suggestion_backdrop_rect(
        &self,
        window: &Window,
    ) -> crate::chrome::popup_backdrop::PopupBackdropRectPx {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the scaled card height fits the native pixel rectangle"
        )]
        let height_px = ((self.visible_height() * window.scale_factor()).round() as i32).max(1);
        crate::chrome::popup_backdrop::PopupBackdropRectPx {
            height_px,
            ..self.geometry.backdrop_rect_px
        }
    }

    fn sync_editor_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let clipboard_selected = self.clipboard_link.is_some() && self.clipboard_selected;
        let (
            open_serial,
            edit_revision,
            browser_edits,
            voice_serial,
            text,
            selection,
            select_all,
            attached,
            placeholder,
        ) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(store, &guard.layout());
            let floating_placeholder =
                !bar.address_only && bar.placement == CommandBarPlacement::Floating;
            let container = store.command_bar().container.as_ref().and_then(|choice| {
                let key = &choice.container;
                store.containers().find(key.profile, &key.id)
            });
            let placeholder = if bar.mode == BarMode::TabSearch {
                kr_i18n::t!("tabs-search-placeholder")
            } else if let Some(keyword) = bar.keyword {
                kr_i18n::t!("address-search-site", site = keyword.name.as_str())
            } else if let Some(container) = container {
                kr_i18n::t!(
                    "containers-container-new-tab",
                    container = container.name.as_str()
                )
            } else if floating_placeholder {
                kr_i18n::t!("navigation-command-launcher")
            } else {
                kr_i18n::t!("address-address")
            };
            // The copied link's row stands for the empty field it belongs to.
            let (text, selection) = if clipboard_selected && bar.nothing_typed {
                (String::new(), AddressSelection::default())
            } else {
                (bar.text.to_owned(), bar.selection)
            };
            (
                bar.open_serial,
                bar.edit_revision,
                bar.browser_edits,
                bar.voice_serial,
                text,
                selection,
                bar.select_all,
                self.geometry.attached,
                placeholder,
            )
        };

        let browser_edit = (browser_edits, clipboard_selected);
        let needs_text_sync = self.synced_open_serial != open_serial
            || self.synced_browser_edit != browser_edit
            || self.synced_edit_revision != edit_revision
            || self.synced_voice_serial != voice_serial;
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });

        self.syncing_editor = true;
        self.input.update(cx, |field, cx| {
            field.set_variant(TextInputVariant::CommandBar { attached }, cx);
            field.set_placeholder(placeholder, cx);
            if needs_text_sync && !composing {
                let start = selection.start as usize;
                let end = (selection.end as usize).max(start);
                if self.synced_open_serial == open_serial && !select_all {
                    field.replace_shown(text, start..end, window, cx);
                } else {
                    if field.value() != text {
                        field.set_value_notifying(text, window, cx);
                    }
                    if select_all {
                        field.select_all(Some(window), cx);
                    } else {
                        field.set_selected_text_range(start..end, window, cx);
                    }
                }
            }
        });
        self.syncing_editor = false;

        if needs_text_sync && !composing {
            self.synced_open_serial = open_serial;
            self.synced_edit_revision = edit_revision;
            self.synced_browser_edit = browser_edit;
            self.synced_voice_serial = voice_serial;
        }
    }

    fn on_editor_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.syncing_editor {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        if !text.is_empty() {
            self.clipboard_link = None;
            self.clipboard_selected = false;
        }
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
            let bar = session.store().command_bar();
            self.synced_edit_revision = bar.edit_revision;
            self.synced_browser_edit = (bar.browser_edits, false);
            session.apply_address_changes(effects.changes, cx);
            dispatch_address_effects(session, effects, cx);
        });
    }

    pub(super) fn show_edit_menu_at(
        &self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hidden && window.is_window_active() {
            self.field().update(cx, |input, cx| {
                input.show_edit_menu_at(position, window, cx);
            });
        }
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
        let serial = self.open_serial;
        cx.defer(move |cx| {
            session_entity.update(cx, |session, cx| {
                if session.store().command_bar().open_serial == serial {
                    session.dismiss_address(cx);
                }
            });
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

    fn visit_clipboard(&mut self, disposition: Disposition, cx: &mut App) -> bool {
        let Some(link) = self
            .clipboard_link
            .take()
            .filter(|_| self.nothing_typed(cx))
        else {
            return false;
        };
        self.clipboard_selected = false;
        let disposition = self.session.upgrade().map_or(disposition, |session| {
            let session = session.read(cx);
            session.store().command_bar().disposition(disposition)
        });
        self.request_dismiss(cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.navigate(&link, disposition, cx));
        true
    }

    fn move_clipboard_selection(&mut self, key: AddressKey, cx: &mut Context<Self>) -> bool {
        if self.clipboard_link.is_none() || !self.nothing_typed(cx) {
            return false;
        }
        let Some(session) = self.session.upgrade() else {
            return false;
        };
        let bar = session.read(cx).store().command_bar();
        let selected = bar.selected();
        if self.clipboard_selected {
            if bar.suggestions().is_empty() {
                return true;
            }
            self.clipboard_selected = false;
            cx.notify();
            // The host's existing selection stays valid while the local row is highlighted.
            return selected.is_some() && key == AddressKey::Down;
        }
        if key == AddressKey::Up && selected == Some(0) || selected.is_none() {
            self.clipboard_selected = true;
            self.suggestions.scroll.scroll_to_reveal_item(0);
            cx.notify();
            return true;
        }
        false
    }

    /// Whether the field is empty but for text the browser shows in it.
    fn nothing_typed(&self, cx: &App) -> bool {
        self.session
            .upgrade()
            .is_some_and(|session| session.read(cx).store().command_bar().nothing_typed())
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

    fn invoke_microphone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        if self.hidden || composing {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        // Recognised text goes in at the caret, so report it first
        // (`command_bar.cpp:313-318`).
        self.report_edit(cx);
        session_entity.update(cx, ShellSession::toggle_dictation);
    }

    /// Moving the caret counts as an edit where it changes something: it ends
    /// dictation, and it keeps the rest of an address the browser filled in.
    fn report_moved_caret(&mut self, cx: &mut Context<Self>) {
        let counts = self.session.upgrade().is_some_and(|session| {
            let session = session.read(cx);
            session.dictation_active() || session.store().command_bar().completed()
        });
        if counts && !self.syncing_editor {
            self.report_edit(cx);
        }
    }

    /// Sends the field's text and selection to the store. Nothing happens when
    /// they already match.
    fn report_edit(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_owned();
        self.on_editor_changed(&text, cx);
    }

    /// Whether this Escape follows another with no edit in between. The first
    /// lets the browser close its suggestions or restore the text, but it can
    /// go on claiming the key while they count as open.
    fn escape_repeats(&mut self, cx: &App) -> bool {
        let Some(session) = self.session.upgrade() else {
            return false;
        };
        let session = session.read(cx);
        if session.dictation_active() {
            return false;
        }
        let bar = session.store().command_bar();
        let at = (bar.open_serial, bar.edit_revision);
        self.escaped_at.replace(at) == Some(at)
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
            guard
                .store()
                .address_key_action(key, modifiers, guard.dictation_active())
        };
        match action {
            AddressKeyAction::None => false,
            AddressKeyAction::StopDictation => {
                session_entity.update(cx, ShellSession::stop_dictation);
                true
            }
            AddressKeyAction::ForwardToBrowser => {
                self.browser.forward_address_key(key, modifiers, cx)
            }
        }
    }

    /// Whether Tab has moved the keyboard from the field to a button beside it.
    fn button_focused(&self, window: &Window, cx: &App) -> bool {
        window.focused(cx).is_some_and(|focused| {
            focused != self.surface_focus && focused != self.field().focus_handle(cx)
        })
    }

    fn on_preview_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(window, cx) {
            return;
        }
        if self.chat.shown() {
            self.on_chat_key_down(event, window, cx);
            return;
        }
        let mods = event.keystroke.modifiers;
        let mut address_mods = Flags::<AddressModifier>::default();
        address_mods.set(AddressModifier::Shift, mods.shift);
        address_mods.set(AddressModifier::Control, mods.control);
        if event.keystroke.key == "down" && mods.alt && !mods.control && !mods.shift {
            self.open_engine_menu(window, cx);
            cx.stop_propagation();
            return;
        }
        let on_button = self.button_focused(window, cx);
        if on_button && event.keystroke.key != "escape" {
            if event.keystroke.key == "tab" && !mods.control && !mods.alt {
                if !self.offers_chat(cx) {
                    self.input.focus_handle(cx).focus(window, cx);
                } else if mods.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
            return;
        }

        match event.keystroke.key.as_str() {
            "l" if mods.control && !mods.shift && !mods.alt && self.geometry.floating() => {
                self.request_focus_page(cx);
                cx.stop_propagation();
            }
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
                if !self.clipboard_selected || !self.visit_clipboard(disposition, cx) {
                    self.accept_command(disposition, cx);
                }
                cx.stop_propagation();
            }
            "escape" => {
                if window.is_window_active() {
                    self.was_window_active = true;
                }
                let repeated = self.escape_repeats(cx);
                let handled =
                    !repeated && self.handle_address_key(AddressKey::Escape, address_mods, cx);
                // The new tab page has nothing else for the keyboard.
                if !handled && !self.geometry.in_page {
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
                // The next Escape restores the text again before it closes the bar.
                self.escaped_at = None;
                if self.move_clipboard_selection(key, cx) {
                    self.sync_editor_from_store(window, cx);
                    cx.stop_propagation();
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
                if self.offers_chat(cx) {
                    if mods.shift {
                        window.focus_prev(cx);
                    } else {
                        self.open_chat(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if self.handle_address_key(AddressKey::Tab, address_mods, cx) {
                    // The browser moved its selection or completed a shortcut.
                } else if mods.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
            "backspace" if !mods.modified() && self.at_shown_keyword(cx) => {
                // Holding the key down to clear the words must not go on to
                // take the site as well.
                if !event.is_held {
                    let _ = self.handle_address_key(AddressKey::Backspace, address_mods, cx);
                }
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
        // A focused button clicks when the key comes up.
        if self.button_focused(window, cx)
            && matches!(event.keystroke.key.as_str(), "enter" | "space")
        {
            return;
        }
        let input_focused = self.field().focus_handle(cx).is_focused(window);
        let composing = self.composing(window, cx);
        let host = Rc::clone(session_entity.read(cx).host());
        forward_unhandled_root_key(&*host, event, input_focused, composing, cx);
    }

    fn render_list_row(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(session_entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let guard = session_entity.read(cx);
        let store = guard.store();
        let bar = store.command_bar();
        let clipboard_link = self.clipboard_link.as_ref().filter(|_| bar.nothing_typed());
        let prefix = usize::from(clipboard_link.is_some());
        let clipboard = index == 0 && prefix != 0;
        let host_index = index.saturating_sub(prefix);
        if !clipboard && bar.waiting_for_suggestions() {
            return render_placeholder_row(index, cx);
        }
        let local_row;
        let row = if let Some(link) = clipboard_link.filter(|_| clipboard) {
            local_row = Suggestion {
                description: link.to_string(),
                ..Suggestion::default()
            };
            &local_row
        } else if let Some(row) = bar.display_suggestions().get(host_index) {
            row
        } else {
            return div().into_any_element();
        };
        let entry = self.suggestions.motion.row(index);
        let snap = SuggestionRowSnapshot {
            index,
            key: if clipboard {
                0
            } else {
                entry.map_or(u64::MAX, |row| row.key)
            },
            count: bar.display_suggestions().len() + prefix,
            row,
            selected: if clipboard {
                self.clipboard_selected
            } else {
                !self.clipboard_selected && bar.display_selected() == Some(host_index)
            },
            hovered: self.suggestions.hovered_row == Some(index),
            request: if clipboard { None } else { bar.request_id() },
            generation: if clipboard { 0 } else { bar.generation },
            can_remove: !clipboard && self.browser.supports_suggestion_snapshots(),
            actionable: clipboard || !bar.suggestions().is_empty(),
            tooltip_host: guard.host(),
            clipboard,
        };
        let blur = launcher_motion::blur_enabled(theme.system);
        let frame = entry.and_then(|entry| entry.sample(Instant::now()));
        let bitmap = |row: &Suggestion| row.icon.and_then(|id| guard.resolve_image(id));
        let content = suggestion_content(row, bitmap(row), snap.selected, clipboard, cx);
        let content = content.into_any_element();
        let content = match (entry, frame.filter(|frame| !frame.rises)) {
            (Some(entry), Some(frame)) => {
                let old = match entry.before() {
                    Before::Nothing => None,
                    Before::Placeholder => Some(placeholder_content(cx).opacity(pulse(0.0))),
                    Before::Row(old) => Some(suggestion_content(
                        old,
                        bitmap(old),
                        snap.selected,
                        false,
                        cx,
                    )),
                };
                frame.replace(old.map(IntoElement::into_any_element), content, blur)
            }
            _ => content,
        };
        let element = render_suggestion_row(
            &snap,
            content,
            cx,
            |this, idx, is_hovered, cx| {
                if this.suggestions.set_hovered(idx, is_hovered) {
                    cx.notify();
                }
            },
            move |this, _, disposition, cx| {
                if clipboard {
                    this.visit_clipboard(disposition, cx);
                } else {
                    this.choose_suggestion(host_index, disposition, cx);
                }
            },
            move |this, _, req, generation| {
                this.suggestions
                    .set_pressed_remove(host_index, req, generation);
            },
            move |this, req, generation, _, cx| {
                this.remove_suggestion(req, generation, host_index, cx);
            },
        );
        match frame.filter(|frame| frame.rises) {
            Some(frame) => frame.rise(element, blur),
            None => element,
        }
    }

    /// Rows of the last batch that the new one has no place for. They fade
    /// where they were while the card closes over them.
    fn render_leaving_rows(&self, session: &ShellSession, cx: &App) -> Option<AnyElement> {
        let leaving = self.suggestions.motion.leaving(Instant::now())?;
        let theme = cx.theme();
        let rows = session
            .store()
            .command_bar()
            .replaced_suggestions()
            .get(leaving.rows.clone())?
            .iter()
            .map(|row| {
                let bitmap = row.icon.and_then(|id| session.resolve_image(id));
                render_leaving_row(row, bitmap, cx)
            });
        let rows = div().w_full().flex().flex_col().children(rows);
        let blur = launcher_motion::blur_enabled(theme.system);
        Some(
            div()
                .absolute()
                .top(self.geometry.results_height)
                .left(OVERLAY.results_padding)
                .right(OVERLAY.results_padding)
                .child(leaving.wrap(rows.into_any_element(), blur))
                .into_any_element(),
        )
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

        let (menu_backdrop, address_only, suggestion_count, microphone, leading, offers_chat) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let bar = present_command_bar(store, &guard.layout());
            let mic = if bar.address_only {
                None
            } else {
                bar.microphone.as_ref().map(Microphone::new)
            };
            let count = result_count(&bar, self.clipboard_link.is_some() && bar.nothing_typed);
            let leading = LeadingIcon::new(bar.keyword, guard);
            (
                bar.menu_backdrop,
                bar.address_only,
                count,
                mic,
                leading,
                bar.offers_chat,
            )
        };

        let has_results = suggestion_count > 0 && self.geometry.results_height > px(0.0);
        let results_element = if has_results {
            div()
                .relative()
                .w_full()
                .flex_shrink_0()
                .child(render_suggestion_viewport(
                    self.geometry.results_height,
                    self.suggestions.scroll.clone(),
                    cx.processor(Self::render_list_row),
                ))
                .children(self.render_leaving_rows(session_entity.read(cx), cx))
                .into_any_element()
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
        let mut input_row = div()
            .w_full()
            .min_h(px(self.geometry.input_height_dip))
            .px(input_margin(self.geometry.attached, &theme))
            .flex()
            .flex_row()
            .items_center()
            .child(self.render_leading_icon(leading, Rc::clone(session_entity.read(cx).host()), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(self.geometry.input_height_dip))
                    .child(self.input.clone()),
            );

        if offers_chat {
            input_row = input_row.children(self.render_chat_hint(cx));
        }
        if let Some(microphone) = microphone {
            let host = Rc::clone(session_entity.read(cx).host());
            input_row = input_row.child(microphone.render(
                host,
                cx.listener(|this, _, window, cx| {
                    this.invoke_microphone(window, cx);
                    cx.stop_propagation();
                }),
                cx,
            ));
        }

        if let Some(frame) = self.geometry.chat.filter(|_| self.chat.shown()) {
            input_row = self.render_chat(frame, session_entity.read(cx), cx);
        }

        let mut inner = div()
            .id("command-bar-content")
            .w_full()
            .flex()
            .flex_col()
            // The dictation light sits beneath the text.
            .when_some(self.voice_glow.fallback_layer(), |inner, layer| {
                inner.child(layer)
            })
            .child(self.chat.arriving(input_row, cx));

        let plugin_rows = |side| {
            (self.geometry.plugin_height > 0.0 && !self.chat.shown() && !address_only)
                .then(|| {
                    session_entity.read(cx).plugin_slot(
                        kr_core::plugin::slots::SlotId::CommandBarResults,
                        side,
                        cx,
                    )
                })
                .flatten()
        };
        inner = inner.children(plugin_rows(crate::plugins::slots::SlotSide::Before));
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

        let inner = inner
            .children(plugin_rows(crate::plugins::slots::SlotSide::After))
            .when_some(self.edge_shimmer.fallback_layer(), |inner, layer| {
                inner.child(layer)
            });
        let inner_animated = self.motion.wrap(inner, u64::from(self.open_serial));

        let visible_height = self.visible_height();
        let card = div()
            .id("command-bar-card")
            .relative()
            .w(px(self.geometry.card_bounds.width))
            .h(px(visible_height))
            .max_h(px(visible_height))
            .rounded(radius)
            .overflow_hidden()
            .bg(card_bg)
            .shadow(theme.surface_shadows(Vec::new()))
            .border(OVERLAY.border_width)
            .border_color(card_border)
            .child(inner_animated);

        let insets = self.geometry.shadow_insets;

        let root = div()
            .id("command-bar-popup-root")
            .track_focus(&self.surface_focus)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                kr_ui::text_menu::close(window.window_handle().window_id(), cx);
            })
            .on_scroll(cx.listener(|this, _, window, cx| {
                crate::chrome::tooltip::tooltip_dismiss(cx);
                kr_ui::text_menu::close(window.window_handle().window_id(), cx);
                this.close_menu(cx);
            }))
            .capture_key_down(cx.listener(Self::on_preview_key_down))
            .on_key_down(cx.listener(Self::on_unhandled_key_down))
            .relative()
            .size_full()
            .pl(insets.left_dip())
            .pt(self.geometry.top_inset())
            .pr(insets.right_dip())
            .pb(insets.bottom_dip())
            .when_some(shadow_grid.as_ref(), |root, grid| {
                root.child(
                    div()
                        .absolute()
                        .top(self.geometry.launcher_headroom)
                        .left_0()
                        .right_0()
                        .h(px(visible_height) + insets.top_dip() + insets.bottom_dip())
                        .child(grid.render_layer()),
                )
            })
            .child(card);
        let mut card_bounds = self.geometry.local_card_bounds();
        card_bounds.size.height = px(visible_height);
        let layer = Bounds::new(point(px(0.0), px(0.0)), window.viewport_size());
        let blur_enabled = launcher_motion::blur_enabled(theme.system);
        self.launcher_motion
            .wrap(root, layer, card_bounds, blur_enabled, window, cx)
    }
}

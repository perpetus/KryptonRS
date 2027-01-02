//! Retained menu popup view: native WinAppSDK backdrop, hollow nine-grid
//! outer shadow, scrollable card, flyout/panel/folder rows, and keyboard/dismiss
//! handling (`menu_presenter.cpp`, `app_menu.cpp`).

use std::{cell::Cell, cell::RefCell, num::NonZeroU32, rc::Rc};

use gpui::popup::PopupOptions;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, KeyDownEvent, Pixels, Render, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window, div, px, relative, size, transformed,
};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{FolderId, SpaceId},
    },
    model::{
        appearance::{AppearanceFlag, MenuMaterialKind},
        folder::{FolderCommand, FolderCommandKind},
        glass::GlassRole,
        menu::{MenuKind, MenuTree},
        space::Space,
    },
    presentation::theme::present_theme,
};
use kr_ui::{
    ActiveTheme as _, PopupShadowCache, PopupShadowDepth, PopupShadowSpec,
    popup_entrance::AnchoredEntrance,
    tokens::menus::{MENU_LINE_HEIGHT, SITE_DATA_MENU},
};

use crate::chrome::content_fade::ContentFade;
use crate::{
    Browser, ShellSession,
    chrome::popup_backdrop::{PopupBackdropHandle, PopupBackdropSpec, attach_popup_backdrop},
    host::forward_unhandled_root_key,
    session::rename::FolderMenuEdit,
};

use super::{
    cascade::{MenuCascade, SubmenuTarget},
    fit,
    geometry::{FolderMenuLevel, MenuGeometry, MenuModel, can_add_child_folder},
    panel::{PanelFocusTarget, PanelRenderParams, render_panel_items},
    rows::{
        ActionCallback, FlyoutRenderState, MenuInteractiveRow, MenuRowAction, RowBoundsMap,
        collect_flyout_interactive_rows, collect_folder_interactive_rows, render_flyout_items,
        render_folder_menu_items,
    },
};
use crate::toolbar::ExtensionReorder;

fn menu_shadow_depth(depth: usize) -> PopupShadowDepth {
    let tier = u8::try_from(depth.min(4)).unwrap_or(4);
    PopupShadowDepth::Medium { tier }
}

/// Menu payload supplied by [`super::MenuHost`] to [`MenuPopupView`].
#[derive(Clone, Debug)]
pub(crate) enum MenuPayload {
    Browser {
        request_id: NonZeroU32,
        kind: MenuKind,
        tree: MenuTree,
        full_context: bool,
        anchor: Rect,
    },
    Folder {
        serial: u32,
        folder_id: FolderId,
        anchor: Rect,
    },
}

impl MenuPayload {
    pub(crate) const fn menu_kind(&self) -> Option<MenuKind> {
        match self {
            Self::Browser { kind, .. } => Some(*kind),
            Self::Folder { .. } => None,
        }
    }

    pub(crate) const fn anchor(&self) -> Rect {
        match self {
            Self::Browser { anchor, .. } | Self::Folder { anchor, .. } => *anchor,
        }
    }

    pub(crate) const fn full_context(&self) -> bool {
        match self {
            Self::Browser {
                full_context, tree, ..
            } => *full_context || tree.full_context_menu,
            Self::Folder { .. } => false,
        }
    }
}

/// Active popup view rendering one open browser or local folder menu (root or
/// cascading submenu at `depth >= 1`).
pub(crate) struct MenuPopupView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    cascade: WeakEntity<MenuCascade>,
    depth: usize,
    chain_generation: u64,
    rtl: bool,
    surface_focus: FocusHandle,
    scroll_handle: ScrollHandle,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    backdrop_spec: Option<PopupBackdropSpec>,
    content_fade: ContentFade,
    popup_entrance: AnchoredEntrance,
    content_serial: u64,
    payload: MenuPayload,
    geometry: MenuGeometry,
    placement: Option<PopupOptions>,
    /// In-place drill-down stack used strictly by panel menus (`tree.panel == true`).
    browser_path: Vec<(usize, SharedString)>,
    /// Fixed submenu target when `depth > 0`.
    submenu_target: Option<SubmenuTarget>,
    selected_row: Option<usize>,
    open_submenu_row: Option<usize>,
    last_open_submenu_row: Option<usize>,
    row_bounds: RowBoundsMap,
    extension_reorder: Rc<ExtensionReorder>,
    panel_focus_targets: Vec<PanelFocusTarget>,
    expanded: bool,
    hidden: bool,
    was_window_active: bool,
    programmatic_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl MenuPopupView {
    #[expect(
        clippy::too_many_arguments,
        reason = "popup view initialization wires session, browser, cascade chain, payload, geometry, and close gate"
    )]
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        cascade: WeakEntity<MenuCascade>,
        payload: MenuPayload,
        geometry: MenuGeometry,
        programmatic_close: Rc<Cell<bool>>,
        chain_generation: u64,
        rtl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::create(
            session,
            browser,
            cascade,
            0,
            None,
            payload,
            geometry,
            programmatic_close,
            chain_generation,
            rtl,
            false,
            window,
            cx,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "cascading submenu view wires parent chain metadata, target level, and initial keyboard focus"
    )]
    pub(crate) fn new_submenu(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        payload: MenuPayload,
        geometry: MenuGeometry,
        programmatic_close: Rc<Cell<bool>>,
        cascade: WeakEntity<MenuCascade>,
        depth: usize,
        target: SubmenuTarget,
        chain_generation: u64,
        rtl: bool,
        focus_first_item: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::create(
            session,
            browser,
            cascade,
            depth,
            Some(target),
            payload,
            geometry,
            programmatic_close,
            chain_generation,
            rtl,
            focus_first_item,
            window,
            cx,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared root/submenu popup constructor"
    )]
    fn create(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        cascade: WeakEntity<MenuCascade>,
        depth: usize,
        submenu_target: Option<SubmenuTarget>,
        payload: MenuPayload,
        geometry: MenuGeometry,
        programmatic_close: Rc<Cell<bool>>,
        chain_generation: u64,
        rtl: bool,
        focus_first_item: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface_focus = cx.focus_handle();
        surface_focus.focus(window, cx);
        let expanded = payload.full_context();

        window.set_anchored_popup_hit_bounds(Some(geometry.card_bounds()));

        let (backdrop, backdrop_spec) = attach_initial_backdrop(&session, &geometry, window, cx);
        if let Some(handle) = backdrop.as_ref() {
            let weak = cx.weak_entity();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            }));
        }

        let subscriptions = vec![cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_window_active = true;
                return;
            }
            if !this.hidden && this.was_window_active && !this.programmatic_close.get() {
                let cascade = this.cascade.clone();
                let generation = this.chain_generation;
                cx.defer(move |cx| {
                    drop(cascade.update(cx, |cascade, cx| {
                        cascade.on_window_deactivated(generation, cx);
                    }));
                });
            }
        })];

        let content_fade = ContentFade::new(window);
        let mut view = Self {
            session,
            browser,
            cascade,
            depth,
            chain_generation,
            rtl,
            surface_focus,
            scroll_handle: ScrollHandle::new(),
            backdrop,
            backdrop_spec,
            content_fade,
            popup_entrance: AnchoredEntrance::default(),
            content_serial: 0,
            payload,
            geometry,
            placement: None,
            browser_path: vec![(0, SharedString::default())],
            submenu_target,
            selected_row: None,
            open_submenu_row: None,
            last_open_submenu_row: None,
            row_bounds: Rc::new(RefCell::new(Vec::new())),
            extension_reorder: Rc::new(ExtensionReorder::new(false)),
            panel_focus_targets: Vec::new(),
            expanded,
            hidden: false,
            was_window_active: window.is_window_active(),
            programmatic_close,
            _subscriptions: subscriptions,
        };
        view.play_entry(window, cx);
        if view.is_panel() {
            view.selected_row = Some(0);
        } else if focus_first_item {
            view.select_first_enabled_row(cx);
        }
        view
    }

    pub(crate) fn set_placement(&mut self, placement: PopupOptions) {
        self.placement = Some(placement);
    }

    pub(super) fn place_at_current_size(&self, window: &mut Window, focus: bool) {
        if let Some(placement) = &self.placement {
            window.show_anchored_popup(
                placement,
                size(
                    px(self.geometry.window_width_dip),
                    px(self.geometry.window_height_dip),
                ),
                focus,
            );
        }
    }

    pub(crate) const fn geometry(&self) -> MenuGeometry {
        self.geometry
    }

    pub(super) const fn set_geometry(&mut self, geometry: MenuGeometry) {
        self.geometry = geometry;
    }

    pub(super) const fn is_hidden(&self) -> bool {
        self.hidden
    }

    fn is_panel(&self) -> bool {
        matches!(&self.payload, MenuPayload::Browser { tree, .. } if tree.panel)
    }

    pub(super) fn play_exit(&self, window: &Window, cx: &App) {
        if self.depth == 0
            && self.is_panel()
            && self
                .session
                .upgrade()
                .is_some_and(|session| session.read(cx).presented())
        {
            crate::chrome::anchored_exit::play(
                window,
                self.geometry.card_bounds(),
                self.rtl,
                self.backdrop_spec
                    .map_or(MenuMaterialKind::Default, |spec| spec.material),
                self.backdrop.as_deref(),
                cx,
            );
        }
    }

    pub(crate) fn set_open_submenu_row(
        &mut self,
        row: Option<usize>,
        restore_selection: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(idx) = row {
            self.last_open_submenu_row = Some(idx);
        }
        let mut changed = self.open_submenu_row != row;
        self.open_submenu_row = row;
        if restore_selection && row.is_none() && self.selected_row != self.last_open_submenu_row {
            self.selected_row = self.last_open_submenu_row;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn replay_content_fade(&mut self, window: &Window, cx: &App) {
        self.content_serial = self.content_serial.wrapping_add(1);
        self.content_fade.start(window, cx);
    }

    pub(super) fn play_entry(&mut self, window: &Window, cx: &App) {
        let entry = if self.is_panel() && self.depth == 0 {
            None
        } else {
            self.popup_entrance.start(
                window.anchored_popup_anchor_bounds(),
                self.geometry.card_bounds(),
                self.depth > 0,
                cx,
            )
        };
        let backdrop = self
            .backdrop
            .as_ref()
            .filter(|handle| handle.expects_backdrop(cx));
        if entry.is_none_or(|motion| {
            backdrop.is_some_and(|handle| !handle.play_anchor_entrance(motion))
        }) {
            self.popup_entrance.stop();
            self.replay_content_fade(window, cx);
        } else {
            self.content_fade.stop(window);
        }
    }

    pub(crate) fn prepare_hidden(&mut self, window: &Window, _cx: &mut Context<Self>) {
        self.content_fade.stop(window);
        self.popup_entrance.stop();
        if let Some(backdrop) = &self.backdrop {
            backdrop.stop_anchor_entrance();
        }
        self.hidden = true;
        self.was_window_active = false;
        self.selected_row = None;
        self.open_submenu_row = None;
        self.last_open_submenu_row = None;
        self.row_bounds.borrow_mut().clear();
        self.extension_reorder.cancel_now();
        self.panel_focus_targets.clear();
        window.set_anchored_popup_hit_bounds(None);
    }

    pub(crate) fn prepare_show(
        &mut self,
        payload: MenuPayload,
        chain_generation: u64,
        rtl: bool,
        geometry: MenuGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hidden = false;
        self.was_window_active = false;
        self.chain_generation = chain_generation;
        self.rtl = rtl;
        self.submenu_target = None;
        self.selected_row =
            matches!(&payload, MenuPayload::Browser { tree, .. } if tree.panel).then_some(0);
        self.open_submenu_row = None;
        self.last_open_submenu_row = None;
        self.row_bounds.borrow_mut().clear();
        self.extension_reorder.cancel_now();
        self.panel_focus_targets.clear();
        self.expanded = payload.full_context();
        self.payload = payload;
        self.browser_path.clear();
        self.browser_path.push((0, SharedString::default()));
        self.scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
        self.geometry = geometry;
        window.set_anchored_popup_hit_bounds(Some(self.geometry.card_bounds()));
        self.sync_backdrop_state(window, cx);
        self.surface_focus.focus(window, cx);
        cx.notify();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "re-showing a retained child submenu updates payload, target, generation, direction, and focus"
    )]
    pub(crate) fn prepare_show_submenu(
        &mut self,
        payload: MenuPayload,
        target: SubmenuTarget,
        chain_generation: u64,
        rtl: bool,
        focus_first_item: bool,
        geometry: MenuGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hidden = false;
        self.was_window_active = false;
        self.chain_generation = chain_generation;
        self.rtl = rtl;
        self.submenu_target = Some(target);
        self.selected_row = None;
        self.open_submenu_row = None;
        self.last_open_submenu_row = None;
        self.row_bounds.borrow_mut().clear();
        self.expanded = payload.full_context();
        self.payload = payload;
        self.scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
        self.geometry = geometry;
        window.set_anchored_popup_hit_bounds(Some(self.geometry.card_bounds()));
        self.sync_backdrop_state(window, cx);
        self.surface_focus.focus(window, cx);
        if focus_first_item {
            self.select_first_enabled_row(cx);
        }
        cx.notify();
    }

    pub(crate) fn refresh_in_place(
        &mut self,
        payload: MenuPayload,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.payload = payload;
        if let MenuPayload::Browser {
            tree, full_context, ..
        } = &self.payload
        {
            self.expanded = self.expanded || *full_context || tree.full_context_menu;
            if self.depth == 0 {
                let len = tree.menus.len();
                self.browser_path.retain(|(lvl, _)| *lvl < len);
                if self.browser_path.is_empty() {
                    self.browser_path.push((0, SharedString::default()));
                }
            }
        }
        let prev = self.geometry;
        self.recompute_geometry(window, cx);
        if self.geometry != prev {
            window.set_anchored_popup_hit_bounds(Some(self.geometry.card_bounds()));
        }
        self.sync_backdrop_state(window, cx);
        cx.notify();
        self.geometry != prev
    }

    fn is_cascading(&self) -> bool {
        match &self.payload {
            MenuPayload::Browser { tree, kind, .. } => !tree.panel || *kind == MenuKind::App,
            MenuPayload::Folder { .. } => true,
        }
    }

    fn active_browser_level(&self) -> usize {
        if let Some(SubmenuTarget::Browser { level }) = self.submenu_target {
            level
        } else {
            self.browser_path.last().map_or(0, |(idx, _)| *idx)
        }
    }

    fn active_folder_level(&self) -> FolderMenuLevel {
        if let Some(SubmenuTarget::Folder(level)) = self.submenu_target {
            level
        } else {
            FolderMenuLevel::Root
        }
    }

    fn recompute_geometry(&mut self, window: &Window, cx: &App) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let guard = session_entity.read(cx);
        let store = guard.store();
        match &self.payload {
            MenuPayload::Browser { kind, tree, .. } => {
                let level = self.active_browser_level();
                let model = MenuModel::Browser {
                    kind: *kind,
                    tree,
                    level,
                    expanded: self.expanded,
                    submenu_header: tree.panel && self.in_panel_submenu(),
                };
                let plugin_height = if level == 0 && self.depth == 0 {
                    crate::plugins::mount::menu_slot(*kind)
                        .map_or(0.0, |slot| guard.plugin_slot_height(slot, cx))
                } else {
                    0.0
                };
                self.geometry =
                    MenuGeometry::compute_with_plugin_rows(&model, plugin_height, window, cx);
            }
            MenuPayload::Folder { folder_id, .. } => {
                let Some(folder) = store.folders().find(*folder_id) else {
                    return;
                };
                let can_add_child = can_add_child_folder(store.folders(), *folder_id);
                let model = MenuModel::Folder {
                    folder,
                    can_add_child,
                    spaces: store.workspaces().spaces(),
                    level: self.active_folder_level(),
                };
                self.geometry = MenuGeometry::compute(&model, window, cx);
            }
        }
    }

    fn sync_backdrop_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let material = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            present_theme(
                store.window(),
                store.settings().appearance(),
                store.workspaces(),
                guard.active_workspace_theme(),
            )
            .menu_material
        };

        let spec = PopupBackdropSpec {
            material,
            glass: GlassRole::Menu,
            corner_radius_dip: self.geometry.corner_radius_dip,
            border_thickness_dip: self.geometry.border_thickness_dip,
            content_rect: self.geometry.backdrop_rect_px,
        };

        if let Some(handle) = self.backdrop.as_ref() {
            handle.set_content_rect(self.geometry.backdrop_rect_px, window.scale_factor());
            if self.backdrop_spec != Some(spec) {
                handle.set_spec(spec, cx);
                self.backdrop_spec = Some(spec);
            }
        } else if material != MenuMaterialKind::Solid
            && let Some(handle) = attach_popup_backdrop(window, spec, cx)
        {
            let weak = cx.weak_entity();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            }));
            self.backdrop = Some(handle);
            self.backdrop_spec = Some(spec);
        }
    }

    fn in_panel_submenu(&self) -> bool {
        matches!(&self.payload, MenuPayload::Browser { tree, .. } if tree.panel)
            && self.browser_path.len() > 1
    }

    fn navigate_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_panel_submenu() && self.browser_path.len() > 1 {
            self.extension_reorder.cancel_now();
            self.browser_path.pop();
            self.selected_row = Some(0);
            self.scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
            self.replay_content_fade(window, cx);
            self.resize_after_navigation(window, cx);
        }
    }

    fn interactive_rows(&self, cx: &App) -> Vec<MenuInteractiveRow> {
        match &self.payload {
            MenuPayload::Browser { tree, .. } if !tree.panel => {
                collect_flyout_interactive_rows(tree, self.active_browser_level(), self.expanded)
            }
            MenuPayload::Folder { folder_id, .. } => {
                let Some(session_entity) = self.session.upgrade() else {
                    return Vec::new();
                };
                let guard = session_entity.read(cx);
                let store = guard.store();
                let Some(folder) = store.folders().find(*folder_id) else {
                    return Vec::new();
                };
                let can_add_child = can_add_child_folder(store.folders(), *folder_id);
                collect_folder_interactive_rows(
                    folder,
                    can_add_child,
                    store.workspaces().spaces(),
                    self.active_folder_level(),
                )
            }
            MenuPayload::Browser { .. } => Vec::new(),
        }
    }

    fn select_first_enabled_row(&mut self, cx: &App) {
        if self.is_panel() {
            self.selected_row = Some(0);
            return;
        }
        self.selected_row = self
            .interactive_rows(cx)
            .into_iter()
            .find(|row| row.enabled)
            .map(|row| row.row_idx);
    }

    fn row_bounds_or_fallback(&self, row_idx: usize) -> Bounds<Pixels> {
        if let Some(bounds) = self.row_bounds.borrow().get(row_idx).copied().flatten() {
            return bounds;
        }
        let card = self.geometry.card_bounds();
        Bounds::new(card.origin, size(card.size.width, px(28.0)))
    }

    fn open_cascading_submenu(
        &self,
        row_idx: usize,
        target: SubmenuTarget,
        focus_first_item: bool,
        cx: &mut Context<Self>,
    ) {
        let cascade = self.cascade.clone();
        let depth = self.depth;
        let generation = self.chain_generation;
        let row_bounds = self.row_bounds_or_fallback(row_idx);
        cx.defer(move |cx| {
            drop(cascade.update(cx, |cascade, cx| {
                cascade.open_submenu_immediate(
                    depth,
                    generation,
                    row_idx,
                    target,
                    row_bounds,
                    focus_first_item,
                    cx,
                );
            }));
        });
    }

    fn close_this_submenu(&self, cx: &mut Context<Self>) {
        if self.depth == 0 {
            return;
        }
        let cascade = self.cascade.clone();
        let depth = self.depth;
        cx.defer(move |cx| {
            drop(cascade.update(cx, |cascade, cx| {
                cascade.close_from_depth(depth, true, cx);
            }));
        });
    }

    fn resize_after_navigation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recompute_geometry(window, cx);
        self.place_at_current_size(window, false);
        window.set_anchored_popup_hit_bounds(Some(self.geometry.card_bounds()));
        self.sync_backdrop_state(window, cx);
        cx.notify();
    }

    fn request_dismiss(&self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        match &self.payload {
            MenuPayload::Browser { request_id, .. } => {
                let id = *request_id;
                cx.defer(move |cx| {
                    session_entity.update(cx, |s, cx| {
                        let _ = s.dismiss_menu(id, cx);
                    });
                });
            }
            MenuPayload::Folder { serial, .. } => {
                let expected = *serial;
                cx.defer(move |cx| {
                    session_entity.update(cx, |s, cx| {
                        s.dismiss_folder_menu(Some(expected), cx);
                    });
                });
            }
        }
    }

    fn handle_action(
        &mut self,
        action: MenuRowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            MenuRowAction::Command {
                command_id,
                keep_open,
            } => {
                let MenuPayload::Browser {
                    request_id, kind, ..
                } = self.payload
                else {
                    return;
                };
                if let Some(session_entity) = self.session.upgrade() {
                    session_entity.update(cx, |s, cx| {
                        s.invoke_menu_command(request_id, command_id, cx);
                        if !keep_open {
                            let _ = s.dismiss_menu(request_id, cx);
                        }
                    });
                }
                // Translation submenus auto-navigate back after a keep-open choice
                // (`app_menu.cpp:268-278`).
                if keep_open && kind == MenuKind::Action && self.in_panel_submenu() {
                    let generation = self.chain_generation;
                    let expected_level = self.browser_path.last().map(|(lvl, _)| *lvl);
                    let weak = cx.weak_entity();
                    let handle = window.window_handle();
                    cx.defer(move |cx| {
                        drop(handle.update(cx, |_, window, cx| {
                            drop(weak.update(cx, |this, cx| {
                                if !this.hidden
                                    && this.chain_generation == generation
                                    && this.browser_path.len() > 1
                                    && this.browser_path.last().map(|(lvl, _)| *lvl)
                                        == expected_level
                                {
                                    this.navigate_back(window, cx);
                                }
                            }));
                        }));
                    });
                }
            }
            MenuRowAction::Dismiss => self.request_dismiss(cx),
            MenuRowAction::ReorderableTileCommand { menu, action_id } => {
                let command_id = match &self.payload {
                    MenuPayload::Browser { tree, .. } => tree
                        .menus
                        .get(menu)
                        .and_then(|rows| {
                            rows.iter()
                                .find(|tile| tile.reorderable_extension == Some(action_id))
                        })
                        .and_then(|tile| tile.submenu)
                        .and_then(|sub| tree.menus.get(sub))
                        .and_then(|commands| commands.first())
                        .filter(|cmd| cmd.enabled)
                        .map(|cmd| cmd.command_id),
                    MenuPayload::Folder { .. } => None,
                };
                if let Some(command_id) = command_id
                    && let MenuPayload::Browser { request_id, .. } = self.payload
                    && let Some(session_entity) = self.session.upgrade()
                {
                    session_entity.update(cx, |s, cx| {
                        s.invoke_menu_command(request_id, command_id, cx);
                        let _ = s.dismiss_menu(request_id, cx);
                    });
                }
            }
            MenuRowAction::ReorderableTileSubmenu { menu, action_id } => {
                let target = match &self.payload {
                    MenuPayload::Browser { tree, kind, .. } => tree
                        .menus
                        .get(menu)
                        .and_then(|rows| {
                            rows.iter()
                                .find(|tile| tile.reorderable_extension == Some(action_id))
                        })
                        .and_then(|tile| {
                            let level = tile.submenu?;
                            let title = if *kind == MenuKind::Action
                                && let Some(meta) = tile.metadata.as_ref()
                                && !meta.accessible_name.is_empty()
                            {
                                SharedString::from(meta.accessible_name.clone())
                            } else {
                                SharedString::from(tile.label.clone())
                            };
                            Some((level, title))
                        }),
                    MenuPayload::Folder { .. } => None,
                };
                if let Some((level, title)) = target {
                    self.handle_action(MenuRowAction::NavigateSubmenu { level, title }, window, cx);
                }
            }
            MenuRowAction::NavCommand(cmd) => {
                crate::session::commands::request(
                    &self.session,
                    kr_core::command::UiCommand::Navigation(
                        kr_core::command::navigation::NavigationAction::Step(cmd),
                    ),
                    kr_core::command::CommandOrigin::Menu,
                    cx,
                );
                self.request_dismiss(cx);
            }
            MenuRowAction::ExpandMore => {
                if !self.expanded {
                    self.expanded = true;
                    let cascade = self.cascade.clone();
                    cx.defer(move |cx| {
                        drop(cascade.update(cx, |cascade, _| cascade.on_root_expanded()));
                    });
                    self.resize_after_navigation(window, cx);
                }
            }
            MenuRowAction::NavigateSubmenu { level, title } => {
                if let MenuPayload::Browser { tree, .. } = &self.payload
                    && tree.panel
                    && level < tree.menus.len()
                {
                    self.extension_reorder.cancel_now();
                    self.browser_path.push((level, title));
                    self.selected_row = Some(0);
                    self.scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
                    self.replay_content_fade(window, cx);
                    self.resize_after_navigation(window, cx);
                }
            }
            MenuRowAction::NavigateBack => self.navigate_back(window, cx),
            MenuRowAction::OpenSubmenu { row_idx, target } => {
                self.open_cascading_submenu(row_idx, target, false, cx);
            }
            MenuRowAction::HoverRow {
                row_idx,
                target,
                hovered,
            } => {
                if hovered && row_idx != usize::MAX && self.selected_row.is_some() {
                    self.selected_row = None;
                    cx.notify();
                }
                let cascade = self.cascade.clone();
                let depth = self.depth;
                let generation = self.chain_generation;
                let row_bounds = self.row_bounds_or_fallback(row_idx);
                cx.defer(move |cx| {
                    drop(cascade.update(cx, |cascade, cx| {
                        cascade.on_row_hovered(
                            depth, generation, row_idx, target, row_bounds, hovered, cx,
                        );
                    }));
                });
            }
            MenuRowAction::LiveFolderOption(folder, option) => {
                let session = self.session.clone();
                let browser = Rc::clone(&self.browser);
                cx.defer(move |cx| {
                    let Some(session) = session.upgrade() else {
                        return;
                    };
                    let Some(value) =
                        session
                            .read(cx)
                            .store()
                            .folders()
                            .find(folder)
                            .filter(|folder| {
                                folder.live_kind != kr_core::model::folder::LiveFolderProvider::Off
                            })
                    else {
                        return;
                    };
                    let mut interval = value.live_interval_minutes;
                    let mut source = value.live_source.clone();
                    match option {
                        super::live_options::LiveOption::Interval(minutes) => interval = minutes,
                        super::live_options::LiveOption::Filter(filter) => {
                            source.clear();
                            source.push_str(filter);
                        }
                    }
                    let provider = value.live_kind;
                    let limit = value.live_max_items;
                    let _updated = browser.folder_command(
                        &FolderCommand {
                            kind: FolderCommandKind::SetLive,
                            folder: Some(folder),
                            live_kind: provider,
                            live_source: &source,
                            live_interval_minutes: interval,
                            live_max_items: limit,
                            ..FolderCommand::default()
                        },
                        cx,
                    );
                });
                self.request_dismiss(cx);
            }
            MenuRowAction::LiveFolderSignIn(folder) => {
                let session = self.session.clone();
                let browser = Rc::clone(&self.browser);
                self.request_dismiss(cx);
                cx.defer(move |cx| {
                    if session.upgrade().is_some_and(|session| {
                        session.read(cx).store().folders().find(folder).is_some()
                    }) {
                        browser.navigate(
                            crate::session::live_folder::LOGIN_URL,
                            kr_core::model::navigation::Disposition::NewTab,
                            cx,
                        );
                    }
                });
            }
            MenuRowAction::ChangeFolderIcon(folder) => {
                if let MenuPayload::Folder { serial, .. } = self.payload {
                    let session = self.session.clone();
                    cx.defer(move |cx| {
                        drop(session.update(cx, |s, cx| {
                            s.request_folder_menu_edit(serial, folder, FolderMenuEdit::Icon, cx);
                        }));
                    });
                }
            }
            MenuRowAction::FolderCommand {
                folder,
                kind,
                space,
                live_provider,
            } => {
                if kind == FolderCommandKind::Rename {
                    if let MenuPayload::Folder { serial, .. } = self.payload {
                        let session = self.session.clone();
                        cx.defer(move |cx| {
                            drop(session.update(cx, |s, cx| {
                                s.request_folder_menu_edit(
                                    serial,
                                    folder,
                                    FolderMenuEdit::Rename,
                                    cx,
                                );
                            }));
                        });
                    }
                    return;
                }
                if kind == FolderCommandKind::SetLive {
                    if let MenuPayload::Folder { serial, .. } = self.payload {
                        let session = self.session.clone();
                        cx.defer(move |cx| {
                            drop(session.update(cx, |s, cx| {
                                s.request_folder_menu_edit(
                                    serial,
                                    folder,
                                    FolderMenuEdit::Live(live_provider),
                                    cx,
                                );
                            }));
                        });
                    }
                    return;
                }
                let create = kind == FolderCommandKind::Create;
                let cmd = FolderCommand {
                    kind,
                    folder: (!create).then_some(folder),
                    parent: create.then_some(folder),
                    space,
                    ..FolderCommand::default()
                };
                crate::session::commands::request(
                    &self.session,
                    kr_core::command::UiCommand::Folders(cmd),
                    kr_core::command::CommandOrigin::Menu,
                    cx,
                );
                self.request_dismiss(cx);
            }
        }
    }

    fn cycle_selected_row(&mut self, forward: bool, cx: &mut Context<Self>) {
        let rows = self.interactive_rows(cx);
        let enabled: Vec<usize> = rows
            .iter()
            .filter(|row| row.enabled)
            .map(|row| row.row_idx)
            .collect();
        if enabled.is_empty() {
            return;
        }
        let next = match self
            .selected_row
            .and_then(|cur| enabled.iter().position(|&idx| idx == cur))
        {
            Some(pos) => {
                if forward {
                    enabled.get((pos + 1) % enabled.len()).copied()
                } else {
                    let prev = if pos == 0 { enabled.len() - 1 } else { pos - 1 };
                    enabled.get(prev).copied()
                }
            }
            None => {
                if forward {
                    enabled.first().copied()
                } else {
                    enabled.last().copied()
                }
            }
        };
        if self.selected_row != next {
            self.selected_row = next;
            let cascade = self.cascade.clone();
            let generation = self.chain_generation;
            cx.defer(move |cx| {
                drop(cascade.update(cx, |cascade, _| cascade.cancel_pending_open(generation)));
            });
            cx.notify();
        }
    }

    fn on_preview_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let open_key = if self.rtl { "left" } else { "right" };
        let close_key = if self.rtl { "right" } else { "left" };

        if key == "escape" {
            if self.depth > 0 {
                self.close_this_submenu(cx);
            } else {
                self.request_dismiss(cx);
            }
            cx.stop_propagation();
            return;
        }

        if key == close_key {
            if self.depth > 0 {
                self.close_this_submenu(cx);
                cx.stop_propagation();
                return;
            }
            if self.in_panel_submenu() {
                self.navigate_back(window, cx);
                cx.stop_propagation();
                return;
            }
        }

        if key == "backspace" && self.in_panel_submenu() {
            self.navigate_back(window, cx);
            cx.stop_propagation();
            return;
        }

        if self.is_panel() {
            if key == open_key
                && let Some(MenuRowAction::OpenSubmenu { row_idx, target }) = self
                    .selected_row
                    .and_then(|idx| self.panel_focus_targets.get(idx))
                    .map(|entry| &entry.activate)
            {
                self.open_cascading_submenu(*row_idx, *target, true, cx);
                cx.stop_propagation();
            } else {
                self.handle_panel_key_down(event, window, cx);
            }
            return;
        }

        match key {
            "down" => {
                self.cycle_selected_row(true, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.cycle_selected_row(false, cx);
                cx.stop_propagation();
            }
            "home" => {
                let first = self
                    .interactive_rows(cx)
                    .into_iter()
                    .find(|row| row.enabled)
                    .map(|row| row.row_idx);
                if self.selected_row != first {
                    self.selected_row = first;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "end" => {
                let last = self
                    .interactive_rows(cx)
                    .into_iter()
                    .rev()
                    .find(|row| row.enabled)
                    .map(|row| row.row_idx);
                if self.selected_row != last {
                    self.selected_row = last;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            key if key == open_key => {
                if let Some(selected) = self.selected_row
                    && let Some(row) = self
                        .interactive_rows(cx)
                        .into_iter()
                        .find(|r| r.row_idx == selected && r.enabled)
                    && let Some(target) = row.submenu
                {
                    self.open_cascading_submenu(selected, target, true, cx);
                    cx.stop_propagation();
                }
            }
            "enter" | "space" => {
                if let Some(selected) = self.selected_row
                    && let Some(row) = self
                        .interactive_rows(cx)
                        .into_iter()
                        .find(|r| r.row_idx == selected && r.enabled)
                {
                    if let Some(target) = row.submenu {
                        self.open_cascading_submenu(selected, target, true, cx);
                    } else {
                        self.handle_action(row.activate, window, cx);
                    }
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    fn handle_panel_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.panel_focus_targets.len();
        if count == 0 {
            return;
        }
        let key = event.keystroke.key.as_str();
        let shift = event.keystroke.modifiers.shift;
        let next = match key {
            "down" | "right" => Some(self.selected_row.map_or(0, |cur| (cur + 1) % count)),
            "up" | "left" => Some(
                self.selected_row
                    .map_or(count - 1, |cur| if cur == 0 { count - 1 } else { cur - 1 }),
            ),
            "tab" => Some(if shift {
                self.selected_row
                    .map_or(count - 1, |cur| if cur == 0 { count - 1 } else { cur - 1 })
            } else {
                self.selected_row.map_or(0, |cur| (cur + 1) % count)
            }),
            "home" => Some(0),
            "end" => Some(count - 1),
            "enter" | "space" => {
                if let Some(action) = self
                    .selected_row
                    .and_then(|idx| self.panel_focus_targets.get(idx))
                    .map(|target| target.activate.clone())
                {
                    if let MenuRowAction::OpenSubmenu { row_idx, target } = action {
                        self.open_cascading_submenu(row_idx, target, true, cx);
                    } else {
                        self.handle_action(action, window, cx);
                    }
                    cx.stop_propagation();
                }
                return;
            }
            _ => None,
        };
        if let Some(idx) = next {
            if self.selected_row != Some(idx) {
                self.selected_row = Some(idx);
                cx.notify();
            }
            cx.stop_propagation();
        }
    }

    fn on_unhandled_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let host = Rc::clone(session_entity.read(cx).host());
        forward_unhandled_root_key(&*host, event, false, false, cx);
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.content_fade.settle_if_disabled(window, cx);
        if self.popup_entrance.settle_if_disabled(cx)
            && let Some(backdrop) = &self.backdrop
        {
            backdrop.stop_anchor_entrance();
        }
        if self.hidden {
            return div().into_any_element();
        }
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
                depth: menu_shadow_depth(self.depth),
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

        let weak_action = cx.weak_entity();
        let on_action: ActionCallback = Rc::new(move |action, window, cx| {
            drop(weak_action.update(cx, |this, cx| {
                this.handle_action(action, window, cx);
            }));
        });

        let flyout_state = FlyoutRenderState {
            selected_row: self.selected_row,
            open_submenu_row: self.open_submenu_row,
            row_bounds: &self.row_bounds,
        };

        let rows: Vec<AnyElement> = {
            let guard = session_entity.read(cx);
            let store = guard.store();

            match &self.payload {
                MenuPayload::Browser { kind, tree, .. } => {
                    if tree.panel {
                        let title = self.browser_path.last().map(|(_, title)| title.as_ref());
                        let level = self.active_browser_level();
                        let shortcut_symbols = store
                            .settings()
                            .appearance()
                            .flags
                            .has(AppearanceFlag::ShortcutSymbols);
                        let can_move_extension_action = guard.browser().can_move_extension_action();
                        render_panel_items(
                            &mut PanelRenderParams {
                                kind: *kind,
                                tree,
                                level,
                                path_len: self.browser_path.len(),
                                submenu_title: title,
                                shortcut_symbols,
                                rtl: self.rtl,
                                focused_index: self.selected_row,
                                open_submenu_row: self.open_submenu_row,
                                row_bounds: &self.row_bounds,
                                session: &self.session,
                                can_move_extension_action,
                                extension_reorder: &self.extension_reorder,
                                focus_targets: &mut self.panel_focus_targets,
                                images: guard,
                                on_action: &on_action,
                            },
                            window,
                            cx,
                        )
                    } else {
                        let level = self.active_browser_level();
                        render_flyout_items(
                            tree,
                            level,
                            self.expanded,
                            &flyout_state,
                            guard,
                            &on_action,
                            window,
                            cx,
                        )
                    }
                }
                MenuPayload::Folder { folder_id, .. } => {
                    if let Some(folder) = store.folders().find(*folder_id) {
                        let can_add_child = can_add_child_folder(store.folders(), *folder_id);
                        let spaces: &[Space] = store.workspaces().spaces();
                        render_folder_menu_items(
                            folder,
                            can_add_child,
                            spaces,
                            self.active_folder_level(),
                            &flyout_state,
                            &on_action,
                            cx,
                        )
                    } else {
                        Vec::new()
                    }
                }
            }
        };

        let card_pad = if self.geometry.panel_app {
            theme.sizes.app_menu.app_frame_padding
        } else if self.geometry.tiled {
            SITE_DATA_MENU.gap
        } else {
            theme.sizes.menu.padding
        };
        let radius = px(self.geometry.corner_radius_dip);
        let border_w = px(self.geometry.border_thickness_dip);
        let card_bg = if expects_backdrop {
            gpui::transparent_black().into()
        } else {
            theme.menu.background
        };

        // The command strip stays above the scrolling part of a page menu.
        let page_header = matches!(&self.payload, MenuPayload::Browser { tree, .. }
            if self.active_browser_level() == 0 && !tree.panel && tree.page_context
                && kr_core::presentation::menus::page_commands::page_menu_commands(tree)
                    .iter().any(Option::is_some));
        let mut rows = rows.into_iter();
        let header: Vec<_> = rows
            .by_ref()
            .take(if page_header { 2 } else { 0 })
            .collect();
        let plugin_slot = match &self.payload {
            MenuPayload::Browser { kind, .. }
                if self.depth == 0 && self.active_browser_level() == 0 =>
            {
                crate::plugins::mount::menu_slot(*kind)
            }
            MenuPayload::Browser { .. } | MenuPayload::Folder { .. } => None,
        };
        let plugin_rows =
            |side| plugin_slot.and_then(|slot| session_entity.read(cx).plugin_slot(slot, side, cx));
        let body = div()
            .id("menu-scroll-body")
            .w_full()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            // The rows keep their height where the card is too small for them.
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(plugin_rows(crate::plugins::slots::SlotSide::Before))
                    .children(rows)
                    .children(plugin_rows(crate::plugins::slots::SlotSide::After)),
            );
        let (rows_scroll, geometry, menu) =
            (self.scroll_handle.clone(), self.geometry, cx.weak_entity());

        let content = self.content_fade.wrap(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .on_children_prepainted(move |_, window, cx| {
                    fit::check(&rows_scroll, &geometry, &menu, window, cx);
                })
                .children(header)
                .child(body),
            self.content_serial,
        );
        let is_cascading = self.is_cascading();
        let cascade_hover = self.cascade.clone();
        let depth = self.depth;
        let generation = self.chain_generation;
        let card = div()
            .id("menu-popup-card")
            .relative()
            .w(px(self.geometry.card_width_dip))
            .h(px(self.geometry.card_height_dip))
            .max_h(px(self.geometry.card_height_dip))
            .flex()
            .flex_col()
            .p(card_pad)
            .rounded(radius)
            .overflow_hidden()
            .bg(card_bg)
            .shadow(theme.surface_shadows(Vec::new()))
            .when(self.geometry.border_thickness_dip > 0.0, |el| {
                el.border(border_w).border_color(theme.menu.border)
            })
            .when(is_cascading, |el| {
                el.on_hover(move |&hovered, _window, cx| {
                    let cascade = cascade_hover.clone();
                    cx.defer(move |cx| {
                        drop(cascade.update(cx, |cascade, _| {
                            cascade.on_card_hovered(depth, generation, hovered);
                        }));
                    });
                })
            })
            .child(content);

        let insets = self.geometry.shadow_insets;

        let root = div()
            .id("menu-popup-root")
            .track_focus(&self.surface_focus)
            .capture_key_down(cx.listener(Self::on_preview_key_down))
            .on_key_down(cx.listener(Self::on_unhandled_key_down))
            .relative()
            .size_full()
            // `MenuGeometry` sizes the card for this line height.
            .line_height(relative(MENU_LINE_HEIGHT))
            .pl(insets.left_dip())
            .pt(insets.top_dip())
            .pr(insets.right_dip())
            .pb(insets.bottom_dip())
            .when_some(shadow_grid.as_ref(), |root, grid| {
                root.child(div().absolute().inset_0().child(grid.render_layer()))
            })
            .child(card);
        let card_bounds = self.geometry.card_bounds();
        if let Some(sample) = self.popup_entrance.sample(
            Bounds::new(
                gpui::point(px(0.0), px(0.0)),
                size(
                    px(self.geometry.window_width_dip),
                    px(self.geometry.window_height_dip),
                ),
            ),
            window,
            cx,
        ) {
            window.set_anchored_popup_hit_bounds(Some(sample.input_bounds(card_bounds)));
            transformed(root, sample.transform).into_any_element()
        } else {
            window.set_anchored_popup_hit_bounds(Some(card_bounds));
            root.into_any_element()
        }
    }
}

fn attach_initial_backdrop(
    session: &WeakEntity<ShellSession>,
    geometry: &MenuGeometry,
    window: &Window,
    cx: &mut App,
) -> (
    Option<Box<dyn PopupBackdropHandle>>,
    Option<PopupBackdropSpec>,
) {
    let Some(session_entity) = session.upgrade() else {
        return (None, None);
    };
    let material = {
        let guard = session_entity.read(cx);
        let store = guard.store();
        present_theme(
            store.window(),
            store.settings().appearance(),
            store.workspaces(),
            guard.active_workspace_theme(),
        )
        .menu_material
    };
    if material == MenuMaterialKind::Solid {
        return (None, None);
    }
    let spec = PopupBackdropSpec {
        material,
        glass: GlassRole::Menu,
        corner_radius_dip: geometry.corner_radius_dip,
        border_thickness_dip: geometry.border_thickness_dip,
        content_rect: geometry.backdrop_rect_px,
    };
    let handle = attach_popup_backdrop(window, spec, cx);
    (handle, Some(spec))
}

#[expect(
    dead_code,
    reason = "Folder rename/space-picker integration will read the active SpaceId directly"
)]
fn active_space_id(spaces: &[Space]) -> Option<SpaceId> {
    spaces.first().and_then(|space| space.id)
}

//! Cascading child-popup coordinator for non-panel menus (`menu_presenter.cpp:712-714, 1036-1038`,
//! `tab_list_folders.cpp:317, 374, 397`, WinUI `CascadingMenuHelper.cpp`).
//!
//! Manages the stack of child `WindowKind::AnchoredPopup` windows (`depth >= 1`),
//! WinUI's 400 ms hover open/close timers, chain-wide activation tracking so focus
//! moving between parent and child popups never dismisses the chain, and
//! deepest-first closing so each `hide_anchored_popup()` hands activation cleanly
//! back to its immediate parent before `SW_HIDE`.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    App, AppContext as _, Bounds, Context, Pixels, Task, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px,
    size,
};
use kr_core::model::menu::MenuKind;
use kr_ui::{ActiveTheme as _, tokens::menus::SUBMENU_SHOW_DELAY_MS};

use crate::chrome::hidden_popups;
use crate::{Browser, ShellHost, ShellSession};

use super::{
    ActiveMenuKey, dismiss_key,
    geometry::{FolderMenuLevel, MenuGeometry, MenuModel, can_add_child_folder},
    view::{MenuPayload, MenuPopupView},
};

/// Identifies which submenu level a cascading child popup displays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubmenuTarget {
    /// Browser `MenuTree::menus[level]` for a non-panel flyout (`tree.panel == false`).
    Browser { level: usize },
    /// Local sidebar folder menu submenu (`Live`, `Move`, `MoveWorkspaces`).
    Folder(FolderMenuLevel),
}

struct ChildPopupSlot {
    popup: Option<WindowHandle<MenuPopupView>>,
    visible: bool,
    open_row_index: Option<usize>,
    target: Option<SubmenuTarget>,
    programmatic_close: Rc<Cell<bool>>,
    allow_close: Rc<Cell<bool>>,
    open_serial: u64,
}

impl ChildPopupSlot {
    fn new() -> Self {
        Self {
            popup: None,
            visible: false,
            open_row_index: None,
            target: None,
            programmatic_close: Rc::new(Cell::new(false)),
            allow_close: Rc::new(Cell::new(false)),
            open_serial: 0,
        }
    }
}

/// Coordinates cascading child submenus, hover delays, and chain-wide
/// activation for one [`super::MenuHost`].
pub(crate) struct MenuCascade {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    root_popup: Option<WindowHandle<MenuPopupView>>,
    root_visible: bool,
    generation: u64,
    active_key: Option<ActiveMenuKey>,
    active_payload: Option<MenuPayload>,
    rtl: bool,
    expanded: bool,
    children: Vec<ChildPopupSlot>,
    opening_in_flight: usize,
    hovered_rows: Vec<Option<(usize, Option<SubmenuTarget>)>>,
    pending_open_timer: Option<Task<()>>,
    pending_close_timer: Option<Task<()>>,
    pending_close_from_depth: Option<usize>,
    deactivation_check_task: Option<Task<()>>,
}

impl MenuCascade {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
    ) -> Self {
        Self {
            session,
            browser,
            host,
            root_popup: None,
            root_visible: false,
            generation: 0,
            active_key: None,
            active_payload: None,
            rtl: false,
            expanded: false,
            children: Vec::new(),
            opening_in_flight: 0,
            hovered_rows: Vec::new(),
            pending_open_timer: None,
            pending_close_timer: None,
            pending_close_from_depth: None,
            deactivation_check_task: None,
        }
    }

    /// Bumps the generation and clears timers before a root popup opens or
    /// re-shows, returning the new generation to pass to the root view.
    pub(crate) fn begin_root_open(
        &mut self,
        key: ActiveMenuKey,
        payload: MenuPayload,
        rtl: bool,
        cx: &mut App,
    ) -> u64 {
        self.close_all_children(cx);
        self.generation = self.generation.wrapping_add(1);
        self.active_key = Some(key);
        self.expanded = payload.full_context();
        self.active_payload = Some(payload);
        self.rtl = rtl;
        self.hovered_rows.clear();
        self.cancel_timers();
        self.deactivation_check_task = None;
        self.generation
    }

    /// Records the live root popup handle once the root window is shown.
    pub(crate) fn attach_root_popup(&mut self, popup: WindowHandle<MenuPopupView>) {
        self.root_popup = Some(popup);
        self.root_visible = true;
    }

    /// Updates open cascading children in place when the host refreshes the
    /// active menu tree (`menu_presenter.cpp:1024-1025`).
    pub(crate) fn on_root_refreshed(&mut self, payload: &MenuPayload, rtl: bool, cx: &mut App) {
        self.rtl = rtl;
        self.expanded = self.expanded || payload.full_context();
        self.active_payload = Some(payload.clone());

        let invalid_depth = self.children.iter().enumerate().find_map(|(idx, slot)| {
            if !slot.visible {
                return None;
            }
            let target = slot.target?;
            (!self.target_valid(payload, target, cx)).then_some(idx + 1)
        });
        if let Some(depth) = invalid_depth {
            self.close_from_depth(depth, true, cx);
        }

        let children_len = self.children.len();
        for idx in 0..children_len {
            let popup = {
                let Some(slot) = self.children.get(idx) else {
                    continue;
                };
                if !slot.visible {
                    continue;
                }
                slot.popup
            };
            let Some(popup) = popup else {
                continue;
            };
            let payload_clone = payload.clone();
            let updated = popup.update(cx, |view, window, cx| {
                let _ = view.refresh_in_place(payload_clone, window, cx);
            });
            if updated.is_err()
                && let Some(slot) = self.children.get_mut(idx)
            {
                slot.popup = None;
                slot.visible = false;
                slot.target = None;
                slot.open_row_index = None;
            }
        }
    }

    /// Marks the active flyout as expanded ("Show more options").
    pub(crate) fn on_root_expanded(&mut self) {
        self.expanded = true;
    }

    /// Closes all child popups deepest-first before the root popup hides so
    /// each `hide_anchored_popup()` hands focus back cleanly to its owner.
    pub(crate) fn on_root_hiding(&mut self, cx: &mut App) {
        self.generation = self.generation.wrapping_add(1);
        self.cancel_timers();
        self.deactivation_check_task = None;
        self.hovered_rows.clear();
        self.close_all_children(cx);
        self.root_visible = false;
        self.active_key = None;
        self.active_payload = None;
    }

    /// Destroys all retained child popup windows deepest-first before the root
    /// window is destroyed.
    pub(crate) fn on_root_destroyed(&mut self, cx: &mut App) {
        self.generation = self.generation.wrapping_add(1);
        self.cancel_timers();
        self.deactivation_check_task = None;
        self.hovered_rows.clear();
        self.root_popup = None;
        self.root_visible = false;
        self.active_key = None;
        self.active_payload = None;

        for slot in self.children.drain(..).rev() {
            slot.programmatic_close.set(true);
            slot.allow_close.set(true);
            if let Some(popup) = slot.popup {
                drop(popup.update(cx, |view, window, cx| {
                    view.prepare_hidden(window, cx);
                    window.hide_anchored_popup();
                    window.remove_window();
                }));
            }
        }
    }

    /// Dismisses whichever menu key is currently active in this chain.
    pub(crate) fn dismiss_active(&self, cx: &mut App) {
        let Some(active_key) = self.active_key else {
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        session_entity.update(cx, |session, cx| {
            dismiss_key(session, active_key, cx);
        });
    }

    /// Clears root handle if the root popup was released externally.
    pub(crate) fn on_root_released(&mut self, cx: &mut App) {
        self.on_root_hiding(cx);
        self.root_popup = None;
    }

    /// Called when the pointer enters or leaves a menu popup card. Entering a
    /// child card cancels any pending close timer on its ancestors
    /// (`MenuFlyoutPresenter::OnPointerEntered`, `MenuFlyoutPresenter_Partial.cpp:763-776`).
    pub(crate) fn on_card_hovered(&mut self, depth: usize, generation: u64, hovered: bool) {
        if generation != self.generation || !self.root_visible || !hovered {
            return;
        }
        if self
            .pending_close_from_depth
            .is_some_and(|from_depth| from_depth <= depth)
        {
            self.pending_close_timer = None;
            self.pending_close_from_depth = None;
        }
        if depth > 0 {
            self.pending_open_timer = None;
        }
    }

    /// Handles pointer hover enter/leave on a row in popup `depth`
    /// (`CascadingMenuHelper::OnPointerEntered` / `OnPointerExited`).
    #[expect(
        clippy::too_many_arguments,
        reason = "row hover carries depth, generation guard, row index, optional target, bounds, and state"
    )]
    pub(crate) fn on_row_hovered(
        &mut self,
        depth: usize,
        generation: u64,
        row_idx: usize,
        target: Option<SubmenuTarget>,
        row_bounds: Bounds<Pixels>,
        hovered: bool,
        cx: &Context<Self>,
    ) {
        if generation != self.generation || !self.root_visible {
            return;
        }
        if self.hovered_rows.len() <= depth {
            self.hovered_rows.resize(depth + 1, None);
        }

        if !hovered {
            if self.hovered_rows.get(depth).copied().flatten() == Some((row_idx, target)) {
                if let Some(slot) = self.hovered_rows.get_mut(depth) {
                    *slot = None;
                }
                self.pending_open_timer = None;
                if target.is_some() && self.has_visible_child_at(depth + 1) {
                    self.schedule_close_from(depth + 1, cx);
                }
            }
            return;
        }

        if let Some(slot) = self.hovered_rows.get_mut(depth) {
            *slot = Some((row_idx, target));
        }

        // Hovering inside popup `depth` keeps `depth` and its ancestors alive.
        if self
            .pending_close_from_depth
            .is_some_and(|from_depth| from_depth <= depth)
        {
            self.pending_close_timer = None;
            self.pending_close_from_depth = None;
        }

        let child_depth = depth + 1;
        if let Some(sub_target) = target {
            if self.child_is_open_with(child_depth, sub_target) {
                self.pending_open_timer = None;
                if self.pending_close_from_depth == Some(child_depth) {
                    self.pending_close_timer = None;
                    self.pending_close_from_depth = None;
                }
                return;
            }
            // Hovering another submenu row at the same depth replaces any open
            // sibling after the show delay; cancel its pending close so it does
            // not fire first and kill this open timer (or close the new child).
            if self
                .pending_close_from_depth
                .is_some_and(|from_depth| from_depth >= child_depth)
            {
                self.pending_close_timer = None;
                self.pending_close_from_depth = None;
            }
            self.pending_open_timer = None;
            let expected_gen = self.generation;
            self.pending_open_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(SUBMENU_SHOW_DELAY_MS))
                    .await;
                drop(this.update(cx, |cascade, cx| {
                    if cascade.generation != expected_gen || !cascade.root_visible {
                        return;
                    }
                    if cascade.hovered_rows.get(depth).copied().flatten()
                        != Some((row_idx, Some(sub_target)))
                    {
                        return;
                    }
                    cascade.open_submenu_now(depth, row_idx, sub_target, row_bounds, false, cx);
                }));
            }));
        } else {
            self.pending_open_timer = None;
            if self.has_visible_child_at(child_depth) {
                self.schedule_close_from(child_depth, cx);
            }
        }
    }

    /// Cancels any pending hover-open timer (e.g., when keyboard navigation
    /// moves the selection inside a menu).
    pub(crate) fn cancel_pending_open(&mut self, generation: u64) {
        if generation == self.generation {
            self.pending_open_timer = None;
        }
    }

    /// Opens a submenu immediately on click, Enter, Space, or Right (Left in RTL).
    #[expect(
        clippy::too_many_arguments,
        reason = "immediate submenu open carries depth, generation guard, row, target, bounds, and focus flag"
    )]
    pub(crate) fn open_submenu_immediate(
        &mut self,
        depth: usize,
        generation: u64,
        row_idx: usize,
        target: SubmenuTarget,
        row_bounds: Bounds<Pixels>,
        focus_first_item: bool,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation || !self.root_visible {
            return;
        }
        self.cancel_timers();
        self.open_submenu_now(depth, row_idx, target, row_bounds, focus_first_item, cx);
    }

    /// Closes child popups from `from_depth` (`>= 1`) down to the deepest open
    /// child in reverse order, optionally restoring keyboard selection on the
    /// parent submenu row.
    pub(crate) fn close_from_depth(
        &mut self,
        from_depth: usize,
        restore_parent_row: bool,
        cx: &mut App,
    ) {
        if from_depth == 0 {
            return;
        }
        if self
            .pending_close_from_depth
            .is_some_and(|pending| pending >= from_depth)
        {
            self.pending_close_timer = None;
            self.pending_close_from_depth = None;
        }
        self.pending_open_timer = None;
        if self.hovered_rows.len() > from_depth {
            self.hovered_rows.truncate(from_depth);
        }

        let start_idx = from_depth - 1;
        let host = Rc::clone(&self.host);
        for idx in (start_idx..self.children.len()).rev() {
            let Some(slot) = self.children.get_mut(idx) else {
                continue;
            };
            slot.open_serial = slot.open_serial.wrapping_add(1);
            slot.target = None;
            slot.open_row_index = None;
            if !slot.visible {
                continue;
            }
            slot.visible = false;
            slot.programmatic_close.set(true);
            if let Some(popup) = slot.popup {
                let updated = popup.update(cx, |view, window, cx| {
                    view.prepare_hidden(window, cx);
                    hidden_popups::hide(window, cx);
                    host.popup_visibility_changed(window, false);
                });
                if updated.is_err() {
                    slot.popup = None;
                }
            }
        }

        let parent_depth = from_depth - 1;
        if let Some(parent_popup) = self.popup_at(parent_depth) {
            drop(parent_popup.update(cx, |view, _window, cx| {
                view.set_open_submenu_row(None, restore_parent_row, cx);
            }));
        }
    }

    /// Schedules a chain-wide activation check on the next UI executor turn.
    ///
    /// When focus moves from parent to child (or child to parent), GPUI queues
    /// `report_active_status(false)` and `report_active_status(true)` in FIFO
    /// order. Spawning onto the same FIFO executor guarantees we run after the
    /// paired activation callback and only dismiss when NO popup in the chain
    /// remains active.
    pub(crate) fn on_window_deactivated(&mut self, generation: u64, cx: &Context<Self>) {
        if generation != self.generation || !self.root_visible {
            return;
        }
        let expected_gen = self.generation;
        self.deactivation_check_task = Some(cx.spawn(async move |this, cx| {
            drop(this.update(cx, |cascade, cx| {
                cascade.deactivation_check_task = None;
                if cascade.generation != expected_gen || !cascade.root_visible {
                    return;
                }
                if cascade.opening_in_flight > 0 || cascade.any_popup_active(cx) {
                    return;
                }
                let Some(active_key) = cascade.active_key else {
                    return;
                };
                let Some(session_entity) = cascade.session.upgrade() else {
                    return;
                };
                session_entity.update(cx, |session, cx| {
                    dismiss_key(session, active_key, cx);
                });
            }));
        }));
    }

    fn close_all_children(&mut self, cx: &mut App) {
        if !self.children.is_empty() {
            self.close_from_depth(1, false, cx);
        }
    }

    fn cancel_timers(&mut self) {
        self.pending_open_timer = None;
        self.pending_close_timer = None;
        self.pending_close_from_depth = None;
    }

    fn schedule_close_from(&mut self, from_depth: usize, cx: &Context<Self>) {
        if self
            .pending_close_from_depth
            .is_some_and(|existing| existing <= from_depth)
            && self.pending_close_timer.is_some()
        {
            return;
        }
        let expected_gen = self.generation;
        self.pending_close_from_depth = Some(from_depth);
        self.pending_close_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(SUBMENU_SHOW_DELAY_MS))
                .await;
            drop(this.update(cx, |cascade, cx| {
                cascade.pending_close_timer = None;
                cascade.pending_close_from_depth = None;
                if cascade.generation != expected_gen || !cascade.root_visible {
                    return;
                }
                cascade.close_from_depth(from_depth, false, cx);
            }));
        }));
    }

    fn popup_at(&self, depth: usize) -> Option<WindowHandle<MenuPopupView>> {
        if depth == 0 {
            self.root_visible.then_some(self.root_popup).flatten()
        } else {
            self.children
                .get(depth - 1)
                .filter(|slot| slot.visible)
                .and_then(|slot| slot.popup)
        }
    }

    fn has_visible_child_at(&self, depth: usize) -> bool {
        depth > 0
            && self
                .children
                .get(depth - 1)
                .is_some_and(|slot| slot.visible)
    }

    fn child_is_open_with(&self, depth: usize, target: SubmenuTarget) -> bool {
        depth > 0
            && self
                .children
                .get(depth - 1)
                .is_some_and(|slot| slot.visible && slot.target == Some(target))
    }

    fn any_popup_active(&self, cx: &mut App) -> bool {
        if self.root_visible
            && let Some(root) = self.root_popup
            && root
                .update(cx, |_, window, _| window.is_window_active())
                .unwrap_or(false)
        {
            return true;
        }
        for slot in &self.children {
            if slot.visible
                && let Some(popup) = slot.popup
                && popup
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    fn target_valid(&self, payload: &MenuPayload, target: SubmenuTarget, cx: &App) -> bool {
        match (payload, target) {
            (MenuPayload::Browser { tree, kind, .. }, SubmenuTarget::Browser { level }) => {
                (!tree.panel || *kind == MenuKind::App) && level < tree.menus.len()
            }
            (MenuPayload::Folder { folder_id, .. }, SubmenuTarget::Folder(_)) => {
                self.session.upgrade().is_some_and(|session| {
                    session
                        .read(cx)
                        .store()
                        .folders()
                        .find(*folder_id)
                        .is_some()
                })
            }
            _ => false,
        }
    }

    fn open_submenu_now(
        &mut self,
        parent_depth: usize,
        row_idx: usize,
        target: SubmenuTarget,
        row_bounds: Bounds<Pixels>,
        focus_first_item: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.root_visible {
            return;
        }
        let (Some(payload), Some(active_key), Some(session_entity)) = (
            self.active_payload.clone(),
            self.active_key,
            self.session.upgrade(),
        ) else {
            return;
        };
        if !self.target_valid(&payload, target, cx) {
            return;
        }
        let Some(parent_popup) = self.popup_at(parent_depth) else {
            return;
        };

        let child_depth = parent_depth + 1;
        let slot_idx = child_depth - 1;

        // Close any deeper descendants before opening/switching at `child_depth`.
        if self.children.len() > child_depth {
            self.close_from_depth(child_depth + 1, false, cx);
        }

        let rtl = self.rtl;
        let expanded = self.expanded;

        let Ok(Some((geometry, popup_options))) =
            parent_popup.update(cx, |parent_view, parent_window, cx| {
                let geometry = compute_submenu_geometry(
                    &session_entity,
                    &payload,
                    target,
                    expanded,
                    parent_window,
                    cx,
                )?;
                let parent_card = parent_view.geometry().card_bounds();
                let options = geometry.submenu_popup_options(
                    parent_window.window_handle(),
                    parent_card,
                    row_bounds,
                    rtl,
                    &cx.theme().sizes,
                );
                parent_view.set_open_submenu_row(Some(row_idx), false, cx);
                Some((geometry, options))
            })
        else {
            return;
        };

        while self.children.len() <= slot_idx {
            self.children.push(ChildPopupSlot::new());
        }

        let window_size = size(
            px(geometry.window_width_dip),
            px(geometry.window_height_dip),
        );
        let expected_gen = self.generation;

        // Fast path: reuse retained child popup window at this depth.
        let retained_popup = self.children.get(slot_idx).and_then(|slot| slot.popup);
        if let Some(popup) = retained_popup {
            let Some(slot) = self.children.get_mut(slot_idx) else {
                return;
            };
            slot.open_serial = slot.open_serial.wrapping_add(1);
            slot.programmatic_close.set(false);
            slot.visible = true;
            slot.open_row_index = Some(row_idx);
            slot.target = Some(target);
            self.opening_in_flight += 1;

            let host = Rc::clone(&self.host);
            let shown = popup.update(cx, |view, window, cx| {
                view.prepare_show_submenu(
                    payload.clone(),
                    target,
                    expected_gen,
                    rtl,
                    focus_first_item,
                    geometry,
                    window,
                    cx,
                );
                view.set_placement(popup_options.clone());
                hidden_popups::show(window, &popup_options, window_size, true, cx);
                view.play_entry(window, cx);
                host.popup_visibility_changed(window, true);
            });

            // `show_anchored_popup` executes `SW_SHOW` on a spawned UI task;
            // hold `opening_in_flight` until the turn queued behind it so the
            // parent's deactivation callback never races with the child's show.
            cx.spawn(async move |this, cx| {
                drop(this.update(cx, |cascade, _| {
                    cascade.opening_in_flight = cascade.opening_in_flight.saturating_sub(1);
                }));
            })
            .detach();

            if shown.is_ok() {
                return;
            }
            if let Some(slot) = self.children.get_mut(slot_idx) {
                slot.popup = None;
                slot.visible = false;
                slot.target = None;
                slot.open_row_index = None;
            }
        }

        // Cold path: create the retained child `AnchoredPopup` for this depth.
        let Some(slot) = self.children.get_mut(slot_idx) else {
            return;
        };
        slot.open_serial = slot.open_serial.wrapping_add(1);
        let open_serial = slot.open_serial;
        let programmatic_close = Rc::new(Cell::new(false));
        let allow_close = Rc::new(Cell::new(false));
        slot.programmatic_close = Rc::clone(&programmatic_close);
        slot.allow_close = Rc::clone(&allow_close);
        slot.open_row_index = Some(row_idx);
        slot.target = Some(target);
        self.opening_in_flight += 1;

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::AnchoredPopup(popup_options.clone()),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..Default::default()
        };

        let session_weak = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let host_open = Rc::clone(&self.host);
        let cascade_weak = cx.weak_entity();
        let cascade_release = cx.weak_entity();
        let release_close = Rc::clone(&programmatic_close);
        let release_allow = Rc::clone(&allow_close);
        let close_view = Rc::clone(&programmatic_close);
        let allow_should = Rc::clone(&allow_close);

        let open_task = cx.open_window(options, move |window, cx| {
            host_open.popup_visibility_changed(window, true);

            let cascade_should_close = cascade_weak.clone();
            window.on_window_should_close(cx, move |_, cx| {
                if allow_should.get() {
                    return true;
                }
                let cascade_ref = cascade_should_close.clone();
                cx.defer(move |cx| {
                    drop(cascade_ref.update(cx, |cascade, cx| {
                        cascade.dismiss_active(cx);
                    }));
                });
                false
            });

            cx.new(|cx| {
                let mut view = MenuPopupView::new_submenu(
                    session_weak.clone(),
                    browser,
                    payload,
                    geometry,
                    close_view,
                    cascade_weak,
                    child_depth,
                    target,
                    expected_gen,
                    rtl,
                    focus_first_item,
                    window,
                    cx,
                );
                view.set_placement(popup_options);
                cx.on_release(move |_, cx| {
                    let was_programmatic = release_close.get();
                    let was_allowed = release_allow.get();
                    drop(cascade_release.update(cx, |cascade, _| {
                        if let Some(slot) = cascade.children.get_mut(slot_idx) {
                            slot.popup = None;
                            slot.visible = false;
                            slot.target = None;
                            slot.open_row_index = None;
                        }
                    }));
                    if !was_programmatic && !was_allowed {
                        let session_ref = session_weak.clone();
                        cx.defer(move |cx| {
                            drop(session_ref.update(cx, |session, cx| {
                                dismiss_key(session, active_key, cx);
                            }));
                        });
                    }
                })
                .detach();
                view
            })
        });

        let close_gate = Rc::clone(&programmatic_close);
        let allow_gate = Rc::clone(&allow_close);
        cx.spawn(async move |this, cx| {
            let result = open_task.await;
            drop(this.update(cx, |cascade, cx| {
                cascade.opening_in_flight = cascade.opening_in_flight.saturating_sub(1);
                let still_valid = cascade.generation == expected_gen
                    && cascade.root_visible
                    && cascade
                        .children
                        .get(slot_idx)
                        .is_some_and(|slot| slot.open_serial == open_serial);
                match result {
                    Ok(popup) if still_valid => {
                        if let Some(slot) = cascade.children.get_mut(slot_idx) {
                            slot.popup = Some(popup);
                            slot.visible = true;
                            slot.open_row_index = Some(row_idx);
                            slot.target = Some(target);
                        }
                    }
                    Ok(popup) => {
                        close_gate.set(true);
                        allow_gate.set(true);
                        drop(popup.update(cx, |view, window, cx| {
                            view.prepare_hidden(window, cx);
                            window.remove_window();
                        }));
                    }
                    Err(error) => {
                        log::warn!("menu: failed to open cascading submenu popup: {error:#}");
                        if let Some(slot) = cascade.children.get_mut(slot_idx)
                            && slot.open_serial == open_serial
                        {
                            slot.visible = false;
                            slot.target = None;
                            slot.open_row_index = None;
                        }
                    }
                }
            }));
        })
        .detach();
    }
}

fn compute_submenu_geometry(
    session_entity: &gpui::Entity<ShellSession>,
    payload: &MenuPayload,
    target: SubmenuTarget,
    expanded: bool,
    window: &Window,
    cx: &App,
) -> Option<MenuGeometry> {
    let guard = session_entity.read(cx);
    let store = guard.store();
    match (payload, target) {
        (MenuPayload::Browser { kind, tree, .. }, SubmenuTarget::Browser { level }) => {
            if level >= tree.menus.len() {
                return None;
            }
            let model = MenuModel::Browser {
                kind: *kind,
                tree,
                level,
                expanded,
                // Cascading submenus are their own flyout popups with no back header.
                submenu_header: false,
            };
            Some(MenuGeometry::compute(&model, window, cx))
        }
        (MenuPayload::Folder { folder_id, .. }, SubmenuTarget::Folder(level)) => {
            let folder = store.folders().find(*folder_id)?;
            let can_add_child = can_add_child_folder(store.folders(), *folder_id);
            let model = MenuModel::Folder {
                folder,
                can_add_child,
                spaces: store.workspaces().spaces(),
                level,
            };
            Some(MenuGeometry::compute(&model, window, cx))
        }
        _ => None,
    }
}

//! Prepaint measurement and frame-client publication of interactive chrome
//! controls inside caption drag regions (`shell_view.cpp:4158-4225`).
//!
//! Each control writes window-local bounds into session-owned reusable buffers
//! during prepaint (no `cx.notify()`, host calls, or entity updates). After
//! the frame completes (`window.on_next_frame`), [`crate::ShellSession`] merges
//! header controls, `FloatingSidebarClientBand`, horizontal tabs, top-chrome
//! controls, and `TopControlRows` fallbacks, snaps each rectangle outward to
//! device pixels, and publishes only when changed.

use std::{cell::RefCell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Entity, EntityId, Pixels, Point as GpuiPoint, WeakEntity, Window,
    WindowId, canvas,
};
use kr_core::{
    core::geometry::Rect,
    layout::{
        drawn_captions::CaptionHome,
        shell_layout::ShellLayout,
        window_buttons::{WindowButtonTargets, window_button_targets},
    },
    model::{
        layout::{TabLayout, ToolbarLayout},
        window::{Anchor, AnchorTarget, Element},
    },
};
use kr_ui::{Theme, tokens::chrome::WINDOW_HANDLES};

use crate::{ChromeRoot, ChromeSurface, ShellSession};

use super::host_anchors::HostAnchors;

/// Reveal surface readiness state for caption control measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RevealMeasureState {
    /// Surface is not overlaying/visible.
    Inactive,
    /// Reveal slide/clip animation is in flight; mid-slide bounds stay gated.
    Sliding,
    /// `ChromeRootEvent::RevealSettled { visible: true }` landed; waiting for
    /// the post-settle layout's prepaint pass.
    AwaitingSettledPrepaint,
    /// Settled prepaint has run; settled controls can publish.
    Settled,
}

/// Outcome of assembling and diffing the frame's measured caption controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssembleOutcome {
    /// Result matches `last_published`; no host update needed.
    Unchanged,
    /// A visible steady surface has not completed its first prepaint yet (`None`).
    NotMeasured,
    /// Controls changed relative to `last_published`.
    Changed,
}

/// Latest resolved menu anchor bounds in frame-client DIPs
/// (`chrome_header.cpp:1268, 1279`, `sidebar_chrome.cpp:549-561`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MenuAnchors {
    pub(crate) app_menu: Option<Rect>,
    pub(crate) security_chip: Option<Rect>,
    pub(crate) workspace: Option<Rect>,
    pub(crate) create: Option<Rect>,
}

/// Session-owned reusable buffers collecting per-surface prepaint control
/// bounds without allocations in steady frames.
pub(crate) struct CaptionControlsCollector {
    sidebar_origin: Option<GpuiPoint<Pixels>>,
    toolbar_origin: Option<GpuiPoint<Pixels>>,
    sidebar_measured: bool,
    toolbar_measured: bool,
    sidebar_post_settle_prepaint: bool,
    toolbar_post_settle_prepaint: bool,
    sidebar_header: Vec<Rect>,
    toolbar_header: Vec<Rect>,
    sidebar_address_raw: Option<Rect>,
    toolbar_address_raw: Option<Rect>,
    sidebar_app_menu_raw: Option<Rect>,
    toolbar_app_menu_raw: Option<Rect>,
    sidebar_security_raw: Option<Rect>,
    toolbar_security_raw: Option<Rect>,
    workspace_raw: Option<Rect>,
    create_raw: Option<Rect>,
    sidebar_window_id: Option<WindowId>,
    toolbar_window_id: Option<WindowId>,
    address_anchor_frame: Option<Rect>,
    menu_anchors_frame: MenuAnchors,
    horizontal_tabs: Vec<Rect>,
    top_chrome_new_tab: Option<Rect>,
    /// The joined toolbar's minimize, maximize and close, as drawn.
    window_buttons_raw: [Rect; 3],
    window_buttons_frame: WindowButtonTargets,
    host_anchors: HostAnchors,
    publish_scheduled: bool,
    observed_roots: Vec<EntityId>,
    pending_roots: Vec<Entity<ChromeRoot>>,
    assembled: Vec<Rect>,
    last_published: Option<Vec<Rect>>,
}

impl Default for CaptionControlsCollector {
    fn default() -> Self {
        Self {
            sidebar_origin: None,
            toolbar_origin: None,
            sidebar_measured: false,
            toolbar_measured: false,
            sidebar_post_settle_prepaint: false,
            toolbar_post_settle_prepaint: false,
            sidebar_header: Vec::with_capacity(8),
            toolbar_header: Vec::with_capacity(12),
            sidebar_address_raw: None,
            toolbar_address_raw: None,
            sidebar_app_menu_raw: None,
            toolbar_app_menu_raw: None,
            sidebar_security_raw: None,
            toolbar_security_raw: None,
            workspace_raw: None,
            create_raw: None,
            sidebar_window_id: None,
            toolbar_window_id: None,
            address_anchor_frame: None,
            menu_anchors_frame: MenuAnchors::default(),
            horizontal_tabs: Vec::with_capacity(32),
            top_chrome_new_tab: None,
            window_buttons_raw: [Rect::default(); 3],
            window_buttons_frame: WindowButtonTargets::default(),
            host_anchors: HostAnchors::default(),
            publish_scheduled: false,
            observed_roots: Vec::with_capacity(4),
            pending_roots: Vec::with_capacity(2),
            assembled: Vec::with_capacity(48),
            last_published: None,
        }
    }
}

impl CaptionControlsCollector {
    /// Starts one sidebar prepaint pass, storing its root origin and clearing
    /// previous sidebar header bounds while keeping vector capacity.
    pub(crate) fn begin_sidebar_pass(&mut self, origin: GpuiPoint<Pixels>) {
        self.sidebar_origin = Some(origin);
        self.sidebar_measured = true;
        self.sidebar_post_settle_prepaint = true;
        self.sidebar_header.clear();
        self.sidebar_address_raw = None;
        self.sidebar_app_menu_raw = None;
        self.sidebar_security_raw = None;
        self.workspace_raw = None;
        self.create_raw = None;
        self.host_anchors.begin_surface(true);
    }

    pub(super) fn record_host_anchor(
        &mut self,
        sidebar: bool,
        target: AnchorTarget,
        bounds: Bounds<Pixels>,
    ) {
        self.host_anchors.record(sidebar, target, bounds);
    }

    /// Anchors the browser has to hear about since the last call.
    pub(crate) fn take_host_anchor_changes(&mut self) -> Vec<Anchor> {
        self.host_anchors.take_changes()
    }

    /// Anchors the browser currently holds.
    pub(crate) fn host_anchors(&self) -> &[Anchor] {
        self.host_anchors.published()
    }

    /// Records one interactive control inside the single-sidebar header.
    pub(crate) fn push_sidebar_control(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.sidebar_header.push(rect);
        }
    }

    /// Records the single-sidebar address pill bounds for `Element::Address` anchoring.
    pub(crate) fn set_sidebar_address_anchor(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.sidebar_address_raw = Some(rect);
            self.sidebar_header.push(rect);
        }
    }

    /// Records the app-menu button bounds (`Element::AppMenu`).
    pub(crate) fn set_app_menu_anchor(&mut self, single_sidebar: bool, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if rect.is_empty() {
            return;
        }
        if single_sidebar {
            self.sidebar_app_menu_raw = Some(rect);
            self.sidebar_header.push(rect);
        } else {
            self.toolbar_app_menu_raw = Some(rect);
            self.toolbar_header.push(rect);
        }
    }

    /// Records the site-security button bounds (`Element::SecurityChip`).
    pub(crate) fn set_security_anchor(&mut self, single_sidebar: bool, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if rect.is_empty() {
            return;
        }
        if single_sidebar {
            self.sidebar_security_raw = Some(rect);
        } else {
            self.toolbar_security_raw = Some(rect);
        }
    }

    /// Records the sidebar workspace switcher row bounds (`Element::Workspace`).
    pub(crate) fn set_workspace_anchor(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.workspace_raw = Some(rect);
        }
    }

    /// Records the sidebar create button bounds (`Element::Create`).
    pub(crate) fn set_create_anchor(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.create_raw = Some(rect);
        }
    }

    /// Starts one top-chrome prepaint pass, storing its root origin and clearing
    /// previous toolbar header bounds (plus strip/new-tab when inactive).
    pub(crate) fn begin_toolbar_pass(
        &mut self,
        origin: GpuiPoint<Pixels>,
        clear_strip: bool,
        clear_new_tab: bool,
    ) {
        self.toolbar_origin = Some(origin);
        self.toolbar_measured = true;
        self.toolbar_post_settle_prepaint = true;
        self.toolbar_header.clear();
        self.toolbar_address_raw = None;
        self.toolbar_app_menu_raw = None;
        self.toolbar_security_raw = None;
        self.window_buttons_raw = [Rect::default(); 3];
        self.host_anchors.begin_surface(false);
        if clear_strip {
            self.horizontal_tabs.clear();
        }
        if clear_new_tab {
            self.top_chrome_new_tab = None;
        }
    }

    /// Records the top-toolbar address pill bounds for `Element::Address` anchoring.
    pub(crate) fn set_toolbar_address_anchor(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.toolbar_address_raw = Some(rect);
            self.toolbar_header.push(rect);
        }
    }

    /// Records an address field whose gutters still drag the window. Its
    /// controls are pushed on their own.
    pub(crate) fn set_toolbar_address_field(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.toolbar_address_raw = Some(rect);
        }
    }

    /// Latest resolved `Element::Address` anchor in frame-client DIPs (`shell_view.cpp:4181-4187`).
    pub(crate) const fn address_anchor(&self) -> Option<Rect> {
        self.address_anchor_frame
    }

    /// Latest resolved menu anchor bounds in frame-client DIPs.
    pub(crate) const fn menu_anchors(&self) -> MenuAnchors {
        self.menu_anchors_frame
    }

    /// Converts a surface-local point in DIPs into a zero-sized point [`Rect`]
    /// in frame-client DIPs (`shell_view.cpp:2472-2476`).
    pub(crate) fn point_to_frame(
        &self,
        layout: &ShellLayout,
        sidebar_surface: bool,
        pos: GpuiPoint<Pixels>,
    ) -> Rect {
        let (dx, dy) = if sidebar_surface {
            let ox = self
                .sidebar_origin
                .map_or(layout.sidebar.x, |o| f32::from(o.x));
            let oy = self
                .sidebar_origin
                .map_or(layout.sidebar.y, |o| f32::from(o.y));
            (layout.sidebar.x - ox, layout.sidebar.y - oy)
        } else {
            let ox = self
                .toolbar_origin
                .map_or(layout.toolbar.x, |o| f32::from(o.x));
            let oy = self
                .toolbar_origin
                .map_or(layout.toolbar.y, |o| f32::from(o.y));
            (layout.toolbar.x - ox, layout.toolbar.y - oy)
        };
        Rect {
            x: f32::from(pos.x) + dx,
            y: f32::from(pos.y) + dy,
            width: 0.0,
            height: 0.0,
        }
    }

    /// Converts a surface-local rectangle in DIPs into frame-client DIPs.
    pub(crate) fn bounds_to_frame(
        &self,
        layout: &ShellLayout,
        sidebar_surface: bool,
        bounds: Bounds<Pixels>,
    ) -> Rect {
        let mut rect = gpui_bounds_to_rect(bounds);
        let pt = self.point_to_frame(layout, sidebar_surface, GpuiPoint::default());
        rect.x += pt.x;
        rect.y += pt.y;
        rect
    }

    pub(crate) const fn set_surface_window_id(
        &mut self,
        single_sidebar: bool,
        window_id: WindowId,
    ) {
        if single_sidebar {
            self.sidebar_window_id = Some(window_id);
        } else {
            self.toolbar_window_id = Some(window_id);
        }
    }

    /// Translates frame-client popup coordinates into the anchor window's
    /// local client space (returns `(0, 0)` when single-window preview shares
    /// coordinates, child HWND origin in embed, and `client.origin` for the
    /// hidden 1x1 anchor window).
    pub(crate) fn parent_offset_in_frame(
        &self,
        parent_id: WindowId,
        layout: &ShellLayout,
        client: Rect,
    ) -> (f32, f32) {
        if self.sidebar_window_id == Some(parent_id)
            && let Some(origin) = self.sidebar_origin
        {
            return (
                layout.sidebar.x - f32::from(origin.x),
                layout.sidebar.y - f32::from(origin.y),
            );
        }
        if self.toolbar_window_id == Some(parent_id)
            && let Some(origin) = self.toolbar_origin
        {
            return (
                layout.toolbar.x - f32::from(origin.x),
                layout.toolbar.y - f32::from(origin.y),
            );
        }
        (client.x, client.y)
    }

    /// Arms post-settle prepaint tracking before notifying a settled sidebar reveal.
    pub(crate) fn expect_sidebar_settled_prepaint(&mut self) {
        self.sidebar_post_settle_prepaint = false;
    }

    /// Returns whether a sidebar prepaint ran after [`Self::expect_sidebar_settled_prepaint`].
    pub(crate) const fn take_sidebar_settled_prepaint(&mut self) -> bool {
        let ready = self.sidebar_post_settle_prepaint;
        self.sidebar_post_settle_prepaint = false;
        ready
    }

    /// Arms post-settle prepaint tracking before notifying a settled toolbar reveal.
    pub(crate) fn expect_toolbar_settled_prepaint(&mut self) {
        self.toolbar_post_settle_prepaint = false;
    }

    /// Returns whether a toolbar prepaint ran after [`Self::expect_toolbar_settled_prepaint`].
    pub(crate) const fn take_toolbar_settled_prepaint(&mut self) -> bool {
        let ready = self.toolbar_post_settle_prepaint;
        self.toolbar_post_settle_prepaint = false;
        ready
    }

    /// Records one interactive control inside the top toolbar row.
    pub(crate) fn push_toolbar_control(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.toolbar_header.push(rect);
        }
    }

    /// Records one of the joined toolbar's window buttons.
    pub(crate) fn set_window_button(&mut self, index: usize, bounds: Bounds<Pixels>) {
        if let Some(button) = self.window_buttons_raw.get_mut(index) {
            *button = gpui_bounds_to_rect(bounds);
        }
    }

    /// Where the system takes the pointer for the joined toolbar's window
    /// buttons, as of the last [`Self::assemble`].
    pub(crate) const fn window_buttons(&self) -> WindowButtonTargets {
        self.window_buttons_frame
    }

    /// Starts one horizontal tab strip prepaint pass.
    pub(crate) fn begin_strip_pass(&mut self) {
        self.horizontal_tabs.clear();
        self.top_chrome_new_tab = None;
    }

    /// Records one visible horizontal tab or folder chip bound.
    pub(crate) fn push_horizontal_tab(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.horizontal_tabs.push(rect);
        }
    }

    /// Records the top-chrome new-tab button bound (`TopChrome::AppendDragExclusions`).
    pub(crate) fn set_top_chrome_new_tab(&mut self, bounds: Bounds<Pixels>) {
        let rect = gpui_bounds_to_rect(bounds);
        if !rect.is_empty() {
            self.top_chrome_new_tab = Some(rect);
        }
    }

    /// Queues a standalone reveal window's `ChromeRoot` (in `kr_embed`) for
    /// `RevealSettled` observation outside prepaint if not already observed.
    pub(crate) fn queue_reveal_root_if_needed(&mut self, window: &Window, cx: &App) {
        let Some(Some(root)) = window.root::<ChromeRoot>() else {
            return;
        };
        let surface = root.read(cx).surface();
        if !matches!(
            surface,
            ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal
        ) {
            return;
        }
        let id = root.entity_id();
        if self.observed_roots.contains(&id)
            || self
                .pending_roots
                .iter()
                .any(|queued| queued.entity_id() == id)
        {
            return;
        }
        self.pending_roots.push(root);
    }

    /// Marks `id` as observed and drains queued reveal roots to subscribe outside
    /// prepaint.
    pub(crate) fn take_pending_roots(&mut self, out: &mut Vec<Entity<ChromeRoot>>) {
        out.clear();
        for root in self.pending_roots.drain(..) {
            let id = root.entity_id();
            if !self.observed_roots.contains(&id) {
                self.observed_roots.push(id);
                out.push(root);
            }
        }
    }

    /// Records `id` as observed and returns `true` if it was not already tracked.
    pub(crate) fn mark_root_observed(&mut self, id: EntityId) -> bool {
        if self.observed_roots.contains(&id) {
            return false;
        }
        self.observed_roots.push(id);
        true
    }

    /// Clears the one-shot post-frame publish flag when the scheduled callback runs.
    pub(crate) fn finish_scheduled_publish(&mut self) {
        self.publish_scheduled = false;
    }

    /// Current assembled slice, valid after [`Self::assemble`] returns `Changed`.
    pub(crate) fn assembled(&self) -> &[Rect] {
        &self.assembled
    }

    /// Merges `(a)` header controls, `(b)` `FloatingSidebarClientBand`,
    /// `(c)` visible horizontal tabs, `(d)` top-chrome controls &
    /// `TopControlRows`, and `(f)` outward pixel snapping (`shell_view.cpp:4158-4225`).
    pub(crate) fn assemble(
        &mut self,
        layout: &ShellLayout,
        client: Rect,
        scale: f32,
        theme: &Theme,
        sidebar_reveal: RevealMeasureState,
        toolbar_reveal: RevealMeasureState,
    ) -> AssembleOutcome {
        let awaiting_steady_sidebar =
            layout.sidebar_visible && !layout.sidebar_overlays && !self.sidebar_measured;
        let awaiting_steady_toolbar =
            layout.toolbar_visible && !layout.toolbar_overlays && !self.toolbar_measured;
        if awaiting_steady_sidebar || awaiting_steady_toolbar {
            if self.last_published.is_none() {
                return AssembleOutcome::Unchanged;
            }
            self.last_published = None;
            return AssembleOutcome::NotMeasured;
        }

        let sidebar_controls_ready =
            !layout.sidebar_overlays || matches!(sidebar_reveal, RevealMeasureState::Settled);
        let toolbar_controls_ready =
            !layout.toolbar_overlays || matches!(toolbar_reveal, RevealMeasureState::Settled);

        self.assembled.clear();

        // (a) Header controls (`ChromeHeader::AppendDragExclusions`,
        //     `chrome_header.cpp:1288-1326`) & menu anchors.
        self.address_anchor_frame = None;
        self.menu_anchors_frame = MenuAnchors::default();
        self.host_anchors.begin_frame(layout);
        let sidebar_offset = if layout.sidebar_visible
            && sidebar_controls_ready
            && let Some(origin) = self.sidebar_origin
        {
            Some((
                layout.sidebar.x - f32::from(origin.x),
                layout.sidebar.y - f32::from(origin.y),
            ))
        } else {
            None
        };
        if let Some((dx, dy)) = sidebar_offset {
            self.host_anchors.add_surface(true, dx, dy);
            self.menu_anchors_frame.workspace = self
                .workspace_raw
                .map(|r| r.offset(dx, dy))
                .filter(|r| !r.is_empty());
            self.menu_anchors_frame.create = self
                .create_raw
                .map(|r| r.offset(dx, dy))
                .filter(|r| !r.is_empty());
        }

        if layout.toolbar_layout == ToolbarLayout::Single {
            if let Some((dx, dy)) = sidebar_offset {
                if let Some(addr) = self.sidebar_address_raw {
                    let translated = addr.offset(dx, dy);
                    if !translated.is_empty() {
                        self.address_anchor_frame = Some(translated);
                    }
                }
                self.menu_anchors_frame.app_menu = self
                    .sidebar_app_menu_raw
                    .map(|r| r.offset(dx, dy))
                    .filter(|r| !r.is_empty());
                self.menu_anchors_frame.security_chip = self
                    .sidebar_security_raw
                    .map(|r| r.offset(dx, dy))
                    .filter(|r| !r.is_empty());
                for rect in &self.sidebar_header {
                    push_offset(&mut self.assembled, *rect, dx, dy);
                }
            }
        } else if layout.toolbar_visible
            && toolbar_controls_ready
            && let Some(origin) = self.toolbar_origin
        {
            let dx = layout.toolbar.x - f32::from(origin.x);
            let dy = layout.toolbar.y - f32::from(origin.y);
            self.host_anchors.add_surface(false, dx, dy);
            if let Some(addr) = self.toolbar_address_raw {
                let translated = addr.offset(dx, dy);
                if !translated.is_empty() {
                    self.address_anchor_frame = Some(translated);
                }
            }
            self.menu_anchors_frame.app_menu = self
                .toolbar_app_menu_raw
                .map(|r| r.offset(dx, dy))
                .filter(|r| !r.is_empty());
            self.menu_anchors_frame.security_chip = self
                .toolbar_security_raw
                .map(|r| r.offset(dx, dy))
                .filter(|r| !r.is_empty());
            for rect in &self.toolbar_header {
                push_offset(&mut self.assembled, *rect, dx, dy);
            }
        }
        for (element, bounds) in [
            (Element::Address, self.address_anchor_frame),
            (Element::AppMenu, self.menu_anchors_frame.app_menu),
            (Element::SecurityChip, self.menu_anchors_frame.security_chip),
            (Element::Workspace, self.menu_anchors_frame.workspace),
            (Element::Create, self.menu_anchors_frame.create),
        ] {
            self.host_anchors.add(element, bounds);
        }

        // (b) Floating single-sidebar client band fallback (`shell_view.cpp:3174-3189, 4174`).
        keep_client(
            &mut self.assembled,
            floating_sidebar_client_band(layout, client, theme),
        );

        // (c) Visible horizontal tabs (`shell_view.cpp:4200-4203`, `tab_list.cpp:1140-1152`)
        //     and (d) top chrome new-tab button + `TopControlRows()` (`top_chrome.cpp:177-181`,
        //     `shell_view.cpp:3191-3200, 4204-4209`).
        if layout.tabs != TabLayout::Vertical
            && layout.toolbar_visible
            && toolbar_controls_ready
            && let Some(origin) = self.toolbar_origin
        {
            let dx = layout.toolbar.x - f32::from(origin.x);
            let dy = layout.toolbar.y - f32::from(origin.y);
            let viewport = if layout.tabs == TabLayout::Compact {
                layout.navigation
            } else {
                layout.tab_strip
            };
            for rect in &self.horizontal_tabs {
                let translated = rect.offset(dx, dy);
                if !translated.is_empty() && intersects(translated, viewport) {
                    self.assembled.push(translated);
                }
            }
            if let Some(new_tab) = self.top_chrome_new_tab {
                push_offset(&mut self.assembled, new_tab, dx, dy);
                self.host_anchors
                    .add(Element::NewTab, Some(new_tab.offset(dx, dy)));
            }
        }

        for row in top_control_rows(layout) {
            keep_client(&mut self.assembled, row);
        }

        // (e) The joined toolbar's window buttons, after the fallback rows they
        //     lie in (`shell_view.cpp:4207-4214`).
        self.window_buttons_frame = WindowButtonTargets::default();
        let drawn_captions_ready = match layout.captions.home {
            CaptionHome::None => false,
            CaptionHome::Toolbar => layout.toolbar_visible && toolbar_controls_ready,
            CaptionHome::Sidebar => layout.sidebar_visible && sidebar_controls_ready,
            CaptionHome::Strip => layout.caption_visible,
        };
        if drawn_captions_ready {
            let cells = layout.captions.cells();
            self.window_buttons_frame = cells.map(|cell| [cell, Rect::default()]);
            self.assembled.extend(cells);
        } else if layout.joined_captions
            && layout.toolbar_visible
            && let Some(origin) = self.toolbar_origin
        {
            let dx = layout.toolbar.x - f32::from(origin.x);
            let dy = layout.toolbar.y - f32::from(origin.y);
            self.window_buttons_frame = window_button_targets(
                self.window_buttons_raw.map(|button| button.offset(dx, dy)),
                client,
                layout.toolbar,
                scale,
            );
            self.assembled.extend(
                self.window_buttons_frame
                    .as_flattened()
                    .iter()
                    .filter(|target| !target.is_empty()),
            );
        }

        // (f) Snap outward to device pixels (`shell_view.cpp:4217-4225`).
        let safe_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        for control in &mut self.assembled {
            if control.is_empty() {
                continue;
            }
            let left = (control.x * safe_scale).floor() / safe_scale;
            let top = (control.y * safe_scale).floor() / safe_scale;
            let right = (control.right() * safe_scale).ceil() / safe_scale;
            let bottom = (control.bottom() * safe_scale).ceil() / safe_scale;
            *control = Rect {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
            };
        }

        if self.last_published.as_deref() == Some(self.assembled.as_slice()) {
            return AssembleOutcome::Unchanged;
        }
        let target = self.last_published.get_or_insert_with(Vec::new);
        target.clear();
        target.extend_from_slice(&self.assembled);
        AssembleOutcome::Changed
    }
}

/// Schedules one post-frame publish on `window.on_next_frame` if not already
/// queued for the current frame. Must be called without holding a borrow on
/// `collector`.
pub(crate) fn schedule_caption_publish(
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    session: &WeakEntity<ShellSession>,
    window: &Window,
) {
    let should_schedule = {
        let mut guard = collector.borrow_mut();
        if guard.publish_scheduled {
            false
        } else {
            guard.publish_scheduled = true;
            true
        }
    };
    if !should_schedule {
        return;
    }
    let collector = Rc::clone(collector);
    let session = session.clone();
    window.on_next_frame(move |_, cx| {
        collector.borrow_mut().finish_scheduled_publish();
        drop(session.update(cx, |s, cx| {
            s.observe_pending_reveal_roots(cx);
            s.publish_caption_controls(cx);
        }));
    });
}

/// Zero-paint prepaint probe recording a single-sidebar header control's bounds.
pub(crate) fn sidebar_control_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
) -> AnyElement {
    canvas(
        move |bounds, window, _| {
            let mut guard = collector.borrow_mut();
            guard.set_surface_window_id(true, window.window_handle().window_id());
            guard.push_sidebar_control(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording the address pill bounds both as a drag
/// exclusion and as `Element::Address` anchor.
pub(crate) fn address_anchor_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
    single_sidebar: bool,
) -> AnyElement {
    canvas(
        move |bounds, window, _| {
            let mut guard = collector.borrow_mut();
            guard.set_surface_window_id(single_sidebar, window.window_handle().window_id());
            if single_sidebar {
                guard.set_sidebar_address_anchor(bounds);
            } else {
                guard.set_toolbar_address_anchor(bounds);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording a top-toolbar header control's bounds.
pub(crate) fn toolbar_control_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
) -> AnyElement {
    canvas(
        move |bounds, window, _| {
            let mut guard = collector.borrow_mut();
            guard.set_surface_window_id(false, window.window_handle().window_id());
            guard.push_toolbar_control(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording one of the joined toolbar's window
/// buttons.
pub(crate) fn window_button_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
    index: usize,
) -> AnyElement {
    canvas(
        move |bounds, _, _| collector.borrow_mut().set_window_button(index, bounds),
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording the top-chrome new-tab button's bounds.
pub(crate) fn top_chrome_new_tab_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            collector.borrow_mut().set_top_chrome_new_tab(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording `Element::AppMenu` bounds (plus drag
/// exclusion on its host surface).
pub(crate) fn app_menu_anchor_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
    single_sidebar: bool,
) -> AnyElement {
    canvas(
        move |bounds, window, _| {
            let mut guard = collector.borrow_mut();
            guard.set_surface_window_id(single_sidebar, window.window_handle().window_id());
            guard.set_app_menu_anchor(single_sidebar, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording `Element::SecurityChip` bounds.
pub(crate) fn security_anchor_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
    single_sidebar: bool,
) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            collector
                .borrow_mut()
                .set_security_anchor(single_sidebar, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording `Element::Workspace` bounds.
pub(crate) fn workspace_anchor_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            collector.borrow_mut().set_workspace_anchor(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Zero-paint prepaint probe recording `Element::Create` bounds.
pub(crate) fn create_anchor_probe(collector: Rc<RefCell<CaptionControlsCollector>>) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            collector.borrow_mut().set_create_anchor(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn push_offset(out: &mut Vec<Rect>, rect: Rect, dx: f32, dy: f32) {
    let translated = rect.offset(dx, dy);
    if !translated.is_empty() {
        out.push(translated);
    }
}

pub(super) fn gpui_bounds_to_rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width).max(0.0),
        height: f32::from(bounds.size.height).max(0.0),
    }
}

fn intersects(a: Rect, b: Rect) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && a.x < b.right()
        && b.x < a.right()
        && a.y < b.bottom()
        && b.y < a.bottom()
}

/// Keeps a row whole when no already-measured control intersects it (`shell_view.cpp:4165-4173`).
fn keep_client(out: &mut Vec<Rect>, row: Rect) {
    if !row.is_empty() && !out.iter().any(|&control| intersects(control, row)) {
        out.push(row);
    }
}

/// Client-input control band for the floating single-sidebar header
/// (`FloatingSidebarClientBand`, `shell_view.cpp:3174-3189`).
fn floating_sidebar_client_band(layout: &ShellLayout, client: Rect, theme: &Theme) -> Rect {
    if !layout.sidebar_visible
        || !layout.sidebar_overlays
        || layout.toolbar_layout != ToolbarLayout::Single
    {
        return Rect::default();
    }
    let sidebar = layout.sidebar;
    let sidebar_padding: f32 = theme.spacing.sidebar_padding.into();
    let top_hit_height: f32 = WINDOW_HANDLES.top_hit_height.into();
    let top = sidebar.y + sidebar_padding / 2.0;
    let bottom = sidebar.bottom().min(
        (top + layout.chrome_row_height)
            .max(client.y + layout.native_titlebar.height)
            .max(sidebar.y + top_hit_height),
    );
    Rect {
        x: sidebar.x,
        y: top,
        width: sidebar.width,
        height: (bottom - top).max(0.0),
    }
}

/// Top control rows kept whole until individual controls inside them are
/// measured (`TopControlRows`, `shell_view.cpp:3191-3200`).
fn top_control_rows(layout: &ShellLayout) -> [Rect; 2] {
    if !layout.toolbar_visible {
        return [Rect::default(); 2];
    }
    if layout.tabs == TabLayout::Vertical {
        return [layout.toolbar, Rect::default()];
    }
    let strip = if layout.tab_strip_visible && layout.tabs != TabLayout::Compact {
        layout.tab_strip
    } else {
        Rect::default()
    };
    [layout.navigation, strip]
}

//! Shared anchored popup shell helper for choice dropdowns, icon/emoji
//! picker, accent colour picker, workspace editor dialog, and permission
//! prompt.
//!
//! Enforces Krypton's popup contract:
//! - WinUI hollow nine-grid shadow (`PopupShadowCache`) outside the card;
//! - WinAppSDK system backdrop (`attach_popup_backdrop`) with zero pre-brush flash;
//! - GPUI patch 0011 `set_anchored_popup_hit_bounds(Some(card_bounds))` so
//!   shadow margins pass `HTTRANSPARENT` through to same-thread windows;
//! - `ShellHost::popup_visibility_changed` on open and after `hide_anchored_popup`;
//! - generation/lifecycle-safe external deactivation (`observe_window_activation`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, KeyDownEvent, Pixels, Render, SharedString,
    Subscription, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect, model::appearance::MenuMaterialKind, presentation::theme::present_theme,
};
use kr_ui::{
    ActiveTheme as _, PopupShadowCache, PopupShadowDepth, PopupShadowInsets, PopupShadowSpec,
};

use crate::{
    ShellSession,
    chrome::popup_backdrop::{
        PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
    },
    host::{ShellHost, forward_unhandled_root_key},
};

/// Computed popup card and expanded window bounds for one anchored flyout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FlyoutGeometry {
    pub(crate) card_width_dip: f32,
    pub(crate) card_height_dip: f32,
    scrolling: bool,
    pub(crate) corner_radius_dip: f32,
    pub(crate) border_thickness_dip: f32,
    pub(crate) shadow_insets: PopupShadowInsets,
    pub(crate) show_shadows: bool,
    pub(crate) window_width_dip: f32,
    pub(crate) window_height_dip: f32,
    pub(crate) backdrop_rect_px: PopupBackdropRectPx,
}

impl FlyoutGeometry {
    #[must_use]
    pub(crate) fn compute(
        card_width_dip: f32,
        card_height_dip: f32,
        corner_radius_dip: f32,
        border_thickness_dip: f32,
        window: &Window,
        cx: &App,
    ) -> Self {
        let theme = cx.theme();
        let scale = window.scale_factor().max(0.5);
        let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
        let shadow_insets = if show_shadows {
            PopupShadowInsets::for_depth(PopupShadowDepth::Medium { tier: 0 }, scale)
        } else {
            PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale,
            }
        };

        let visible_size = window
            .display(cx)
            .map(|display| display.visible_bounds().size);
        let cap = |available: Option<Pixels>, shadow: Pixels, requested: f32| {
            let physical = (requested * scale).ceil().max(1.0);
            let available = available.map_or(physical, |extent| {
                (f32::from(extent - shadow) * scale).round().max(1.0)
            });
            physical.min(available) / scale
        };
        let card_w = cap(
            visible_size.map(|work| work.width),
            shadow_insets.horizontal_dip(),
            card_width_dip,
        );
        let card_h = cap(
            visible_size.map(|work| work.height),
            shadow_insets.vertical_dip(),
            card_height_dip,
        );
        let scrolling = card_h < card_height_dip || card_w < card_width_dip;
        let left_dip = f32::from(shadow_insets.left_dip());
        let top_dip = f32::from(shadow_insets.top_dip());
        let right_dip = f32::from(shadow_insets.right_dip());
        let bottom_dip = f32::from(shadow_insets.bottom_dip());

        #[expect(
            clippy::cast_possible_truncation,
            reason = "scaled flyout card dimensions fit i32"
        )]
        let backdrop_rect_px = PopupBackdropRectPx {
            x_px: shadow_insets.left_px.cast_signed(),
            y_px: shadow_insets.top_px.cast_signed(),
            width_px: ((card_w * scale).round() as i32).max(1),
            height_px: ((card_h * scale).round() as i32).max(1),
        };

        Self {
            card_width_dip: card_w,
            card_height_dip: card_h,
            scrolling,
            corner_radius_dip,
            border_thickness_dip,
            shadow_insets,
            show_shadows,
            window_width_dip: card_w + left_dip + right_dip,
            window_height_dip: card_h + top_dip + bottom_dip,
            backdrop_rect_px,
        }
    }

    #[must_use]
    pub(crate) fn card_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(self.shadow_insets.left_dip(), self.shadow_insets.top_dip()),
            size(px(self.card_width_dip), px(self.card_height_dip)),
        )
    }

    #[must_use]
    pub(crate) fn popup_options(
        &self,
        parent: gpui::AnyWindowHandle,
        anchor_rect: Rect,
        rtl: bool,
    ) -> PopupOptions {
        let gpui_anchor = Bounds::new(
            point(px(anchor_rect.x), px(anchor_rect.y)),
            size(
                px(anchor_rect.width.max(0.0)),
                px(anchor_rect.height.max(0.0)),
            ),
        );
        let left_in = self.shadow_insets.left_dip();
        let top_in = self.shadow_insets.top_dip();
        let right_in = self.shadow_insets.right_dip();
        let (anchor, gravity, offset) = if rtl {
            (
                PopupAnchor::BottomRight,
                PopupGravity::BottomLeft,
                point(right_in, px(4.0) - top_in),
            )
        } else {
            (
                PopupAnchor::BottomLeft,
                PopupGravity::BottomRight,
                point(-left_in, px(4.0) - top_in),
            )
        };
        PopupOptions {
            parent,
            anchor_rect: gpui_anchor,
            anchor,
            gravity,
            offset,
            constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::SLIDE_Y
                | PopupConstraintAdjustment::FLIP_X
                | PopupConstraintAdjustment::FLIP_Y,
            grab: true,
        }
    }
}

/// Callback producing the inner element for [`AnchoredCardPopup`].
pub(crate) type FlyoutContentBuilder =
    Rc<dyn Fn(&mut Window, &mut Context<AnchoredCardPopup>) -> AnyElement>;

/// Callback invoked when the popup requests dismissal (Escape, outside deactivation,
/// or external `WM_CLOSE`).
pub(crate) type FlyoutDismissCallback = Rc<dyn Fn(&mut App)>;

/// Reusable popup window view holding backdrop, nine-grid shadow, hit-bounds,
/// focus management, and inner card content.
pub(crate) struct AnchoredCardPopup {
    session: WeakEntity<ShellSession>,
    surface_focus: FocusHandle,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    backdrop_spec: Option<PopupBackdropSpec>,
    geometry: FlyoutGeometry,
    placement: Option<PopupOptions>,
    builder: FlyoutContentBuilder,
    on_dismiss: FlyoutDismissCallback,
    on_escape: Option<FlyoutDismissCallback>,
    text_input_active: bool,
    hidden: bool,
    was_window_active: bool,
    programmatic_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

pub(crate) type FlyoutAfterOpenHook =
    Rc<dyn Fn(&mut AnchoredCardPopup, &mut Window, &mut Context<AnchoredCardPopup>)>;

impl AnchoredCardPopup {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        geometry: FlyoutGeometry,
        builder: FlyoutContentBuilder,
        on_dismiss: FlyoutDismissCallback,
        programmatic_close: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface_focus = cx.focus_handle();

        let (backdrop, backdrop_spec) = Self::attach_backdrop(&session, &geometry, window, cx);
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
                let cb = Rc::clone(&this.on_dismiss);
                cx.defer(move |cx| cb(cx));
            }
        })];

        Self {
            session,
            surface_focus,
            backdrop,
            backdrop_spec,
            geometry,
            placement: None,
            builder,
            on_dismiss,
            on_escape: None,
            text_input_active: false,
            hidden: true,
            was_window_active: false,
            programmatic_close,
            _subscriptions: subscriptions,
        }
    }

    #[expect(
        dead_code,
        reason = "used by Phase 6 workspace editor and permission popups"
    )]
    pub(crate) fn set_on_escape(&mut self, on_escape: Option<FlyoutDismissCallback>) {
        self.on_escape = on_escape;
    }

    pub(crate) fn set_text_input_active(&mut self, active: bool) {
        self.text_input_active = active;
    }

    pub(crate) fn update_geometry(
        &mut self,
        geometry: FlyoutGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hidden || self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        if let Some(placement) = &self.placement {
            window.show_anchored_popup(
                placement,
                size(
                    px(geometry.window_width_dip),
                    px(geometry.window_height_dip),
                ),
                false,
            );
        }
        window.set_anchored_popup_hit_bounds(Some(geometry.card_bounds()));
        self.sync_backdrop(window, cx);
        cx.notify();
    }

    pub(crate) fn prepare_hidden(&mut self, window: &Window) {
        self.hidden = true;
        self.was_window_active = false;
        window.set_anchored_popup_hit_bounds(None);
    }

    pub(crate) fn prepare_show(
        &mut self,
        geometry: FlyoutGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hidden = false;
        self.was_window_active = false;
        self.geometry = geometry;
        window.set_anchored_popup_hit_bounds(Some(geometry.card_bounds()));
        self.sync_backdrop(window, cx);
        self.surface_focus.focus(window, cx);
        cx.notify();
    }

    fn attach_backdrop(
        session: &WeakEntity<ShellSession>,
        geometry: &FlyoutGeometry,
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
            corner_radius_dip: geometry.corner_radius_dip,
            border_thickness_dip: geometry.border_thickness_dip,
            content_rect: geometry.backdrop_rect_px,
        };
        let handle = attach_popup_backdrop(window, spec, cx);
        (handle, Some(spec))
    }

    fn sync_backdrop(&mut self, window: &Window, cx: &mut Context<Self>) {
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

    fn on_preview_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" {
            let cb = self
                .on_escape
                .as_ref()
                .map_or_else(|| Rc::clone(&self.on_dismiss), Rc::clone);
            cx.defer(move |cx| cb(cx));
            cx.stop_propagation();
        }
    }

    fn on_unhandled_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session_entity) = self.session.upgrade() {
            let host = Rc::clone(session_entity.read(cx).host());
            forward_unhandled_root_key(&*host, event, self.text_input_active, false, cx);
        }
    }
}

impl Render for AnchoredCardPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.hidden {
            return div().into_any_element();
        }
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

        let card_bg = if expects_backdrop {
            gpui::transparent_black().into()
        } else {
            theme.menu.background
        };
        let radius = px(self.geometry.corner_radius_dip);
        let border_w = px(self.geometry.border_thickness_dip);
        let body = (self.builder)(window, cx);
        let body = div()
            .id("flyout-card-content")
            .size_full()
            .when(
                self.geometry.scrolling,
                StatefulInteractiveElement::overflow_y_scroll,
            )
            .child(body);

        let card = div()
            .id("flyout-popup-card")
            .relative()
            .w(px(self.geometry.card_width_dip))
            .h(px(self.geometry.card_height_dip))
            .max_h(px(self.geometry.card_height_dip))
            .rounded(radius)
            .overflow_hidden()
            .bg(card_bg)
            .when(self.geometry.border_thickness_dip > 0.0, |el| {
                el.border(border_w).border_color(theme.menu.border)
            })
            .child(body);

        let insets = self.geometry.shadow_insets;
        div()
            .id("flyout-popup-root")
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

/// Retained controller managing one secondary `AnchoredPopup` window.
pub(crate) struct FlyoutWindowController {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    state: Rc<FlyoutWindowState>,
}

#[derive(Default)]
struct FlyoutWindowState {
    popup: Cell<Option<WindowHandle<AnchoredCardPopup>>>,
    pending: Cell<bool>,
    shown: Cell<bool>,
    programmatic_close: Rc<Cell<bool>>,
    allow_close: Cell<Option<Rc<Cell<bool>>>>,
    serial: Cell<u64>,
}

impl FlyoutWindowState {
    fn advance(&self) -> u64 {
        let serial = self.serial.get().wrapping_add(1);
        self.serial.set(serial);
        self.pending.set(false);
        serial
    }
}

struct FlyoutOpen {
    serial: u64,
    placement: PopupOptions,
    geometry: FlyoutGeometry,
    builder: FlyoutContentBuilder,
    on_dismiss: FlyoutDismissCallback,
    after_open: Option<FlyoutAfterOpenHook>,
}

impl FlyoutWindowController {
    #[must_use]
    pub(crate) fn new(session: WeakEntity<ShellSession>, host: Rc<dyn ShellHost>) -> Self {
        Self {
            session,
            host,
            state: Rc::new(FlyoutWindowState::default()),
        }
    }

    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.state.pending.get() || self.state.shown.get()
    }

    pub(crate) fn notify_content(&self, cx: &mut App) {
        if self.state.shown.get()
            && let Some(popup) = self.state.popup.get()
        {
            drop(popup.update(cx, |_, _, cx| cx.notify()));
        }
    }

    /// Resizes the open card to `card_height_dip`, keeping its width and corners.
    pub(crate) fn resize_card(&self, card_height_dip: f32, cx: &mut App) {
        if !self.state.shown.get() {
            return;
        }
        let Some(popup) = self.state.popup.get() else {
            return;
        };
        drop(popup.update(cx, |view, window, cx| {
            let current = view.geometry;
            let geometry = FlyoutGeometry::compute(
                current.card_width_dip,
                card_height_dip,
                current.corner_radius_dip,
                current.border_thickness_dip,
                window,
                cx,
            );
            view.update_geometry(geometry, window, cx);
        }));
    }

    pub(crate) fn hide(&self, cx: &mut App) {
        self.state.advance();
        if !self.state.shown.get() {
            return;
        }
        let Some(popup) = self.state.popup.get() else {
            return;
        };
        self.state.programmatic_close.set(true);
        let host = Rc::clone(&self.host);
        let updated = popup.update(cx, |view, window, _| {
            view.prepare_hidden(window);
            window.hide_anchored_popup();
            host.popup_visibility_changed(window, false);
        });
        self.state.shown.set(false);
        if updated.is_err() {
            self.state.popup.set(None);
            self.state.allow_close.set(None);
        }
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.state.advance();
        self.state.shown.set(false);
        let Some(popup) = self.state.popup.take() else {
            return;
        };
        self.state.programmatic_close.set(true);
        if let Some(gate) = self.state.allow_close.take() {
            gate.set(true);
        }
        drop(popup.update(cx, |view, window, _| {
            view.prepare_hidden(window);
            window.hide_anchored_popup();
            window.remove_window();
        }));
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared flyout open path forwards anchor, geometry, callbacks, and post-open hook"
    )]
    pub(crate) fn open(
        &self,
        parent: gpui::AnyWindowHandle,
        anchor_rect: Rect,
        rtl: bool,
        geometry: FlyoutGeometry,
        builder: FlyoutContentBuilder,
        on_dismiss: FlyoutDismissCallback,
        after_open: Option<FlyoutAfterOpenHook>,
        cx: &mut App,
    ) {
        let serial = self.state.advance();
        self.state.pending.set(true);
        let state = Rc::clone(&self.state);
        let host = Rc::clone(&self.host);
        let session = self.session.clone();
        let on_dismiss = {
            let state = Rc::downgrade(&state);
            Rc::new(move |cx: &mut App| {
                if state
                    .upgrade()
                    .is_some_and(|state| state.serial.get() == serial && state.shown.get())
                {
                    on_dismiss(cx);
                }
            })
        };
        let request = FlyoutOpen {
            serial,
            placement: geometry.popup_options(parent, anchor_rect, rtl),
            geometry,
            builder,
            on_dismiss,
            after_open,
        };
        // Both paths leave the caller's entity lease before the builder or
        // focus hook can borrow that entity again.
        cx.defer(move |cx| {
            if state.serial.get() != serial {
                return;
            }
            if session.upgrade().is_none() {
                state.pending.set(false);
                return;
            }
            if let Some(popup) = state.popup.get() {
                if present_flyout(popup, &request, &state, &*host, cx) {
                    return;
                }
                state.popup.set(None);
                state.allow_close.set(None);
                state.shown.set(false);
            }
            open_flyout_window(request, state, session, host, cx);
        });
    }
}

impl FlyoutOpen {
    fn window_size(&self) -> gpui::Size<Pixels> {
        size(
            px(self.geometry.window_width_dip),
            px(self.geometry.window_height_dip),
        )
    }
}

fn present_flyout(
    popup: WindowHandle<AnchoredCardPopup>,
    request: &FlyoutOpen,
    state: &FlyoutWindowState,
    host: &dyn ShellHost,
    cx: &mut App,
) -> bool {
    if state.serial.get() != request.serial || state.popup.get() != Some(popup) {
        return false;
    }
    popup
        .update(cx, |view, window, cx| {
            state.programmatic_close.set(false);
            view.builder = Rc::clone(&request.builder);
            view.on_dismiss = Rc::clone(&request.on_dismiss);
            view.on_escape = None;
            view.text_input_active = false;
            view.placement = Some(request.placement.clone());
            view.prepare_show(request.geometry, window, cx);
            if let Some(init) = &request.after_open {
                init(view, window, cx);
            }
            if state.serial.get() == request.serial {
                state.shown.set(true);
                state.pending.set(false);
                window.show_anchored_popup(&request.placement, request.window_size(), true);
                host.popup_visibility_changed(window, true);
            }
        })
        .is_ok()
}

fn open_flyout_window(
    request: FlyoutOpen,
    state: Rc<FlyoutWindowState>,
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    cx: &mut App,
) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            request.window_size(),
        ))),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::AnchoredPopup(request.placement.clone()),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        topmost_direct_composition: true,
        ..Default::default()
    };
    let builder = Rc::clone(&request.builder);
    let on_dismiss = Rc::clone(&request.on_dismiss);
    let geometry = request.geometry;
    let programmatic_close = Rc::clone(&state.programmatic_close);
    let allow_close = Rc::new(Cell::new(false));
    let allow_external = Rc::clone(&allow_close);
    let session_check = session.clone();
    let open_task = cx.open_window(options, move |window, cx| {
        let popup = cx.new(|cx| {
            AnchoredCardPopup::new(
                session,
                geometry,
                builder,
                on_dismiss,
                programmatic_close,
                window,
                cx,
            )
        });
        let weak = popup.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            if allow_external.get() {
                return true;
            }
            let weak = weak.clone();
            cx.defer(move |cx| {
                if let Some(popup) = weak.upgrade() {
                    let view = popup.read(cx);
                    if !view.hidden && !view.programmatic_close.get() {
                        let dismiss = Rc::clone(&view.on_dismiss);
                        dismiss(cx);
                    }
                }
            });
            false
        });
        popup
    });
    cx.spawn(async move |cx| {
        let opened = open_task.await;
        cx.update(|cx| {
            let Ok(popup) = opened else {
                if state.serial.get() == request.serial {
                    state.pending.set(false);
                }
                return;
            };
            if state.serial.get() == request.serial && session_check.upgrade().is_some() {
                state.popup.set(Some(popup));
                state.allow_close.set(Some(Rc::clone(&allow_close)));
                if present_flyout(popup, &request, &state, &*host, cx) {
                    return;
                }
                state.pending.set(false);
                state.popup.set(None);
            }
            allow_close.set(true);
            drop(popup.update(cx, |_, window, _| window.remove_window()));
        });
    })
    .detach();
}

/// Computes font family for an arbitrary glyph or Unicode emoji cluster (`sidebar/chrome.rs:2301`).
#[must_use]
pub(crate) fn glyph_font_family(glyph: &str, theme: &kr_ui::Theme) -> SharedString {
    let mut chars = glyph.chars();
    let is_pua = matches!(
        (chars.next(), chars.next()),
        (Some(ch), None) if ('\u{E000}'..='\u{F8FF}').contains(&ch)
    );
    if is_pua {
        theme.typography.icon_family.clone()
    } else {
        theme.typography.emoji_family.clone()
    }
}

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

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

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

        let card_w = card_width_dip.max(1.0);
        let card_h = card_height_dip.max(1.0);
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
        surface_focus.focus(window, cx);
        window.set_anchored_popup_hit_bounds(Some(geometry.card_bounds()));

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
            builder,
            on_dismiss,
            on_escape: None,
            text_input_active: false,
            hidden: false,
            was_window_active: window.is_window_active(),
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

    #[expect(
        dead_code,
        reason = "used by Phase 6 workspace editor and permission popups"
    )]
    pub(crate) fn update_geometry(
        &mut self,
        geometry: FlyoutGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        window.resize(size(
            px(geometry.window_width_dip),
            px(geometry.window_height_dip),
        ));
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
    popup: Rc<RefCell<Option<WindowHandle<AnchoredCardPopup>>>>,
    visible: Rc<Cell<bool>>,
    programmatic_close: Rc<Cell<bool>>,
    allow_close: Rc<Cell<bool>>,
    serial: Rc<Cell<u64>>,
}

impl FlyoutWindowController {
    #[must_use]
    pub(crate) fn new(session: WeakEntity<ShellSession>, host: Rc<dyn ShellHost>) -> Self {
        Self {
            session,
            host,
            popup: Rc::new(RefCell::new(None)),
            visible: Rc::new(Cell::new(false)),
            programmatic_close: Rc::new(Cell::new(false)),
            allow_close: Rc::new(Cell::new(false)),
            serial: Rc::new(Cell::new(0)),
        }
    }

    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.visible.get()
    }

    pub(crate) fn notify_content(&self, cx: &mut App) {
        if self.visible.get()
            && let Some(popup) = *self.popup.borrow()
        {
            drop(popup.update(cx, |_, _, cx| cx.notify()));
        }
    }

    pub(crate) fn hide(&self, cx: &mut App) {
        self.serial.set(self.serial.get().wrapping_add(1));
        let Some(popup) = *self.popup.borrow() else {
            self.visible.set(false);
            return;
        };
        if !self.visible.get() {
            return;
        }
        self.visible.set(false);
        self.programmatic_close.set(true);
        let host = Rc::clone(&self.host);
        let updated = popup.update(cx, |view, window, _| {
            view.prepare_hidden(window);
            window.hide_anchored_popup();
            host.popup_visibility_changed(window, false);
        });
        if updated.is_err() {
            *self.popup.borrow_mut() = None;
        }
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.serial.set(self.serial.get().wrapping_add(1));
        self.visible.set(false);
        let Some(popup) = self.popup.borrow_mut().take() else {
            return;
        };
        self.programmatic_close.set(true);
        self.allow_close.set(true);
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
        &mut self,
        parent: gpui::AnyWindowHandle,
        anchor_rect: Rect,
        rtl: bool,
        geometry: FlyoutGeometry,
        builder: FlyoutContentBuilder,
        on_dismiss: FlyoutDismissCallback,
        after_open: Option<FlyoutAfterOpenHook>,
        cx: &mut App,
    ) {
        let popup_options = geometry.popup_options(parent, anchor_rect, rtl);
        let window_size = size(
            px(geometry.window_width_dip),
            px(geometry.window_height_dip),
        );
        let expected_serial = self.serial.get().wrapping_add(1);
        self.serial.set(expected_serial);

        if let Some(popup) = *self.popup.borrow() {
            self.programmatic_close.set(false);
            let host = Rc::clone(&self.host);
            let shown = popup.update(cx, |view, window, cx| {
                view.builder = Rc::clone(&builder);
                view.on_dismiss = Rc::clone(&on_dismiss);
                view.prepare_show(geometry, window, cx);
                if let Some(init) = after_open.as_ref() {
                    init(view, window, cx);
                }
                window.show_anchored_popup(&popup_options, window_size, true);
                host.popup_visibility_changed(window, true);
            });
            if shown.is_ok() {
                self.visible.set(true);
                return;
            }
            *self.popup.borrow_mut() = None;
            self.visible.set(false);
        }

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::AnchoredPopup(popup_options),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..Default::default()
        };

        let session_weak = self.session.clone();
        let programmatic_close = Rc::clone(&self.programmatic_close);
        let allow_close = Rc::new(Cell::new(false));
        self.allow_close = Rc::clone(&allow_close);
        let host_open = Rc::clone(&self.host);
        let dismiss_external = Rc::clone(&on_dismiss);
        let allow_external = Rc::clone(&allow_close);

        self.visible.set(true);
        let open_task = cx.open_window(options, move |window, cx| {
            host_open.popup_visibility_changed(window, true);
            window.on_window_should_close(cx, move |_, cx| {
                if allow_external.get() {
                    return true;
                }
                let cb = Rc::clone(&dismiss_external);
                cx.defer(move |cx| cb(cx));
                false
            });
            cx.new(|cx| {
                let mut view = AnchoredCardPopup::new(
                    session_weak,
                    geometry,
                    builder,
                    on_dismiss,
                    programmatic_close,
                    window,
                    cx,
                );
                if let Some(init) = after_open.as_ref() {
                    init(&mut view, window, cx);
                }
                view
            })
        });

        let popup_slot = Rc::clone(&self.popup);
        let visible_slot = Rc::clone(&self.visible);
        let serial_slot = Rc::clone(&self.serial);
        let close_gate = Rc::clone(&self.programmatic_close);
        let allow_gate = Rc::clone(&self.allow_close);
        cx.spawn(async move |cx| {
            let Ok(popup) = open_task.await else {
                if serial_slot.get() == expected_serial {
                    visible_slot.set(false);
                }
                return;
            };
            cx.update(|cx| {
                if serial_slot.get() == expected_serial {
                    *popup_slot.borrow_mut() = Some(popup);
                    visible_slot.set(true);
                } else {
                    close_gate.set(true);
                    allow_gate.set(true);
                    drop(popup.update(cx, |view, window, _| {
                        view.prepare_hidden(window);
                        window.remove_window();
                    }));
                }
            });
        })
        .detach();
    }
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

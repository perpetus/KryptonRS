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

mod dialog;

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
    core::geometry::Rect,
    model::{appearance::MenuMaterialKind, glass::GlassRole},
    presentation::theme::present_theme,
};
use kr_ui::{
    ActiveTheme as _, PopupShadowCache, PopupShadowDepth, PopupShadowInsets, PopupShadowSpec,
};

use crate::chrome::hidden_popups;
use crate::{
    ShellSession,
    chrome::{
        content_dialog::DialogPresence,
        popup_backdrop::{
            PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
        },
    },
    host::{ShellHost, forward_unhandled_root_key},
};

use dialog::DrawnExit;
pub(crate) use dialog::{Cover, dialog_extent};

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
    /// A dialog's window, which covers the whole browser window.
    covers: bool,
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
            covers: false,
        }
    }

    /// A card with the corners and the border every menu and popover has.
    #[must_use]
    pub(crate) fn card(width_dip: f32, height_dip: f32, window: &Window, cx: &App) -> Self {
        let theme = cx.theme();
        let radius = theme.corner(
            |corners| corners.popover,
            theme.resolve_radius(theme.sizes.menu.radius),
        );
        let border = theme.sizes.menu.border_width;
        Self::compute(
            width_dip,
            height_dip,
            radius.into(),
            border.into(),
            window,
            cx,
        )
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
    arrow_entrance: kr_ui::popup_entrance::AnchoredEntrance,
    dialog: Option<DialogPresence>,
    was_window_active: bool,
    /// Runs when the keyboard arrives after the first frame.
    focus_when_active: Option<FocusCallback>,
    boost_serial: Option<u32>,
    dismiss_on_deactivation: bool,
    /// Whether a press outside the card closes it.
    light_dismiss: bool,
    /// Whether it stays open while the user works elsewhere.
    rests: bool,
    cover: Cover,
    /// For a dialog that draws its own shade and motion.
    drawn_exit: Option<DrawnExit>,
    /// Card fill without a system backdrop, instead of the menu background.
    solid_fill: Option<fn(&kr_ui::Theme) -> gpui::Rgba>,
    programmatic_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

pub(crate) type FlyoutAfterOpenHook =
    Rc<dyn Fn(&mut AnchoredCardPopup, &mut Window, &mut Context<AnchoredCardPopup>)>;

/// Moves the focus inside a window that has the keyboard.
type FocusCallback = Box<dyn FnOnce(&mut Window, &mut App)>;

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
            let active = window.is_window_active();
            if let Some(serial) = this.boost_serial {
                log::info!(target: "krypton_ui::popup_lifecycle",
                    "boost: serial {serial} activation active={active}, hidden={}, dismiss_on_deactivation={}",
                    this.hidden, this.dismiss_on_deactivation);
            }
            if active {
                this.was_window_active = true;
                if let Some(focus) = this.focus_when_active.take() {
                    focus(window, cx);
                }
                return;
            }
            if !this.hidden
                && this.was_window_active
                && !this.programmatic_close.get()
                && this.dismiss_on_deactivation
            {
                log::info!(target: "krypton_ui::popup_lifecycle", "flyout: window deactivated");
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
            arrow_entrance: kr_ui::popup_entrance::AnchoredEntrance::default(),
            dialog: geometry.covers.then(|| DialogPresence::new(window)),
            was_window_active: false,
            focus_when_active: None,
            boost_serial: None,
            dismiss_on_deactivation: !geometry.covers,
            light_dismiss: !geometry.covers,
            rests: false,
            cover: Cover::default(),
            drawn_exit: None,
            solid_fill: None,
            programmatic_close,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn set_on_escape(&mut self, on_escape: Option<FlyoutDismissCallback>) {
        self.on_escape = on_escape;
    }

    /// Runs `focus` on the next frame if the window has the keyboard by then.
    /// On Linux the browser may hand the keyboard over later, and `focus` waits
    /// for it.
    pub(crate) fn focus_when_active(
        &mut self,
        window: &Window,
        cx: &Context<Self>,
        focus: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        self.focus_when_active = None;
        let popup = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            if window.is_window_active() {
                focus(window, cx);
            } else if cfg!(target_os = "linux") {
                drop(popup.update(cx, |popup, _| {
                    if !popup.hidden {
                        popup.focus_when_active = Some(Box::new(focus));
                    }
                }));
            }
        });
    }

    /// Uses an explicit host outside-press notification for light dismissal.
    pub(crate) fn dismiss_on_outside_press(&mut self) {
        self.dismiss_on_deactivation = false;
    }

    /// Leaves the card open while the user works elsewhere.
    pub(crate) fn stay_open(&mut self) {
        self.dismiss_on_deactivation = false;
        self.light_dismiss = false;
        self.rests = true;
    }

    /// Fills the card with `fill` when no system backdrop draws behind it.
    pub(crate) fn set_solid_fill(&mut self, fill: fn(&kr_ui::Theme) -> gpui::Rgba) {
        self.solid_fill = Some(fill);
    }

    /// Re-anchors the shown card in place, as a dragged native panel moves.
    fn move_anchor(&mut self, anchor_rect: Bounds<Pixels>, window: &mut Window) {
        if self.hidden {
            return;
        }
        let Some(placement) = &mut self.placement else {
            return;
        };
        if placement.anchor_rect == anchor_rect {
            return;
        }
        placement.anchor_rect = anchor_rect;
        window.show_anchored_popup(
            placement,
            size(
                px(self.geometry.window_width_dip),
                px(self.geometry.window_height_dip),
            ),
            false,
        );
    }

    /// Re-anchors the shown card beside another window, or beside the same one
    /// after that window has moved.
    fn move_to(
        &mut self,
        parent: gpui::AnyWindowHandle,
        anchor_rect: Bounds<Pixels>,
        window: &mut Window,
    ) {
        if self.hidden {
            return;
        }
        let Some(placement) = &mut self.placement else {
            return;
        };
        placement.parent = parent;
        placement.anchor_rect = anchor_rect;
        window.show_anchored_popup(
            placement,
            size(
                px(self.geometry.window_width_dip),
                px(self.geometry.window_height_dip),
            ),
            false,
        );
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
        self.arrow_entrance.stop();
        if let Some(backdrop) = &self.backdrop {
            backdrop.stop_anchor_entrance();
        }
        self.was_window_active = false;
        self.focus_when_active = None;
        window.set_anchored_popup_hit_bounds(None);
    }

    pub(crate) fn start_arrow_entrance(&mut self, window: &Window, rtl: bool, cx: &App) {
        let backdrop = self
            .backdrop
            .as_ref()
            .filter(|handle| handle.expects_backdrop(cx));
        if backdrop.is_some()
            && self
                .backdrop_spec
                .is_some_and(|spec| spec.material == MenuMaterialKind::Mica)
        {
            return;
        }
        if let Some(motion) = self.arrow_entrance.start_arrow(
            window.anchored_popup_anchor_bounds(),
            self.geometry.card_bounds(),
            rtl,
            cx,
        ) && backdrop.is_some_and(|handle| !handle.play_anchor_entrance(motion))
        {
            self.arrow_entrance.stop();
        }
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
        let Some(session_entity) = session.upgrade().filter(|_| !geometry.covers) else {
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

    fn sync_backdrop(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade().filter(|_| !self.geometry.covers) else {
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
        if self.dialog.is_some() {
            return self.render_dialog(window, cx);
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
        } else if let Some(fill) = self.solid_fill {
            fill(&theme)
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
            .shadow(theme.surface_shadows(Vec::new()))
            .when(self.geometry.border_thickness_dip > 0.0, |el| {
                el.border(border_w).border_color(theme.menu.border)
            })
            .child(body);

        let insets = self.geometry.shadow_insets;
        let root = div()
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
            .child(card);
        let card = self.geometry.card_bounds();
        let viewport = Bounds::new(point(px(0.0), px(0.0)), window.viewport_size());
        if self.arrow_entrance.settle_if_disabled(cx)
            && let Some(backdrop) = &self.backdrop
        {
            backdrop.stop_anchor_entrance();
        }
        if let Some(sample) = self.arrow_entrance.sample(viewport, window, cx) {
            window.set_anchored_popup_hit_bounds(Some(sample.input_bounds(card)));
            gpui::transformed(root, sample.transform).into_any_element()
        } else {
            window.set_anchored_popup_hit_bounds(Some(card));
            root.into_any_element()
        }
    }
}

/// Retained controller managing one secondary `AnchoredPopup` window.
pub(crate) struct FlyoutWindowController {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    state: Rc<FlyoutWindowState>,
    arrow_exit: bool,
    on_failure: Option<FlyoutDismissCallback>,
}

#[derive(Default)]
struct FlyoutWindowState {
    popup: Cell<Option<WindowHandle<AnchoredCardPopup>>>,
    pending: Cell<bool>,
    shown: Cell<bool>,
    programmatic_close: Rc<Cell<bool>>,
    allow_close: Cell<Option<Rc<Cell<bool>>>>,
    serial: Cell<u64>,
    rtl: Cell<bool>,
    /// Whether the window opens without taking the keyboard.
    passive: Cell<bool>,
}

impl FlyoutWindowState {
    fn advance(&self) -> u64 {
        let serial = self.serial.get().wrapping_add(1);
        self.serial.set(serial);
        self.pending.set(false);
        serial
    }
}

/// Hides one shown flyout window.
struct FlyoutHide {
    popup: WindowHandle<AnchoredCardPopup>,
    host: Rc<dyn ShellHost>,
    presented: bool,
    animated: bool,
    rtl: bool,
}

impl FlyoutHide {
    /// Returns false when the window is gone or is being updated.
    fn run(&self, cx: &mut App) -> bool {
        self.popup
            .update(cx, |view, window, cx| {
                if let Some(serial) = view.boost_serial {
                    log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} hiding popup");
                }
                // A dialog stays on screen, without input, while it closes.
                let leaving = self.presented && view.leave_dialog(window, cx);
                if !leaving {
                    view.prepare_hidden(window);
                }
                self.host.set_flyout_light_dismiss(window, None);
                if !leaving {
                    hidden_popups::hide(window, cx);
                }
                self.host.popup_visibility_changed(window, false);
                if self.animated {
                    crate::chrome::anchored_exit::play(
                        window,
                        view.geometry.card_bounds(),
                        self.rtl,
                        view.backdrop_spec
                            .map_or(MenuMaterialKind::Default, |spec| spec.material),
                        view.backdrop.as_deref(),
                        cx,
                    );
                }
            })
            .is_ok()
    }
}

struct FlyoutOpen {
    serial: u64,
    placement: PopupOptions,
    geometry: FlyoutGeometry,
    boost_serial: Option<u32>,
    builder: FlyoutContentBuilder,
    on_dismiss: FlyoutDismissCallback,
    after_open: Option<FlyoutAfterOpenHook>,
    on_failure: Option<FlyoutDismissCallback>,
}

impl FlyoutWindowController {
    #[must_use]
    pub(crate) fn new(session: WeakEntity<ShellSession>, host: Rc<dyn ShellHost>) -> Self {
        Self {
            session,
            host,
            state: Rc::new(FlyoutWindowState::default()),
            arrow_exit: false,
            on_failure: None,
        }
    }

    #[must_use]
    pub(crate) fn with_arrow_exit(mut self) -> Self {
        self.arrow_exit = true;
        self
    }

    /// Runs `callback` when the system can't create the window.
    #[must_use]
    pub(crate) fn with_failure(mut self, callback: FlyoutDismissCallback) -> Self {
        self.on_failure = Some(callback);
        self
    }

    /// Chooses whether the next window to open takes the keyboard.
    pub(crate) fn set_passive(&self, passive: bool) {
        self.state.passive.set(passive);
    }

    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.state.pending.get() || self.state.shown.get()
    }

    /// Redraws the open card with its owner's current state. The redraw waits
    /// for the running update to end, because a click inside the card is
    /// already updating its window.
    pub(crate) fn notify_content(&self, cx: &mut App) {
        if self.state.shown.get()
            && let Some(popup) = self.state.popup.get()
        {
            cx.defer(move |cx| drop(popup.update(cx, |_, _, cx| cx.notify())));
        }
    }

    /// Moves the open card to `anchor_rect` in its parent window's coordinates.
    pub(crate) fn move_anchor(&self, anchor_rect: Bounds<Pixels>, cx: &mut App) {
        if !self.state.shown.get() {
            return;
        }
        if let Some(popup) = self.state.popup.get() {
            drop(popup.update(cx, |view, window, _| view.move_anchor(anchor_rect, window)));
        }
    }

    /// Moves the open card to `anchor_rect` in the coordinates of `parent`.
    pub(crate) fn move_to(
        &self,
        parent: gpui::AnyWindowHandle,
        anchor_rect: Bounds<Pixels>,
        cx: &mut App,
    ) {
        if !self.state.shown.get() {
            return;
        }
        if let Some(popup) = self.state.popup.get() {
            drop(popup.update(cx, |view, window, _| {
                view.move_to(parent, anchor_rect, window);
            }));
        }
    }

    /// Resizes the open card to `card_height_dip`, keeping its width and corners.
    pub(crate) fn resize_card(&self, card_height_dip: f32, cx: &mut App) {
        self.resize_card_to(None, card_height_dip, cx);
    }

    pub(crate) fn resize_card_to(&self, width: Option<f32>, card_height_dip: f32, cx: &mut App) {
        if !self.state.shown.get() {
            return;
        }
        let Some(popup) = self.state.popup.get() else {
            return;
        };
        drop(popup.update(cx, |view, window, cx| {
            let current = view.geometry;
            let geometry = FlyoutGeometry::compute(
                width.unwrap_or(current.card_width_dip),
                card_height_dip,
                current.corner_radius_dip,
                current.border_thickness_dip,
                window,
                cx,
            );
            view.update_geometry(geometry, window, cx);
            let target = view.light_dismiss.then(|| crate::FlyoutLightDismiss {
                card: geometry.card_bounds(),
                dismiss: Rc::clone(&view.on_dismiss),
            });
            self.host.set_flyout_light_dismiss(window, target);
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
        let presented = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).presented());
        let hiding = FlyoutHide {
            popup,
            host: Rc::clone(&self.host),
            presented,
            animated: self.arrow_exit && presented,
            rtl: self.state.rtl.get(),
        };
        let hidden = hiding.run(cx);
        self.state.shown.set(false);
        if hidden {
            return;
        }
        // A click inside the card is still updating its window, so the window
        // hides once that update ends. Without the retry it would stay on
        // screen with no owner left to close it.
        let state = Rc::clone(&self.state);
        cx.defer(move |cx| {
            if state.shown.get() || state.popup.get() != Some(popup) || hiding.run(cx) {
                return;
            }
            state.popup.set(None);
            state.allow_close.set(None);
        });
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
        self.open_placed(
            geometry.popup_options(parent, anchor_rect, rtl),
            rtl,
            geometry,
            builder,
            on_dismiss,
            after_open,
            None,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards the geometry and popup lifecycle hooks"
    )]
    pub(crate) fn open_placed(
        &self,
        placement: PopupOptions,
        rtl: bool,
        geometry: FlyoutGeometry,
        builder: FlyoutContentBuilder,
        on_dismiss: FlyoutDismissCallback,
        after_open: Option<FlyoutAfterOpenHook>,
        boost_serial: Option<u32>,
        cx: &mut App,
    ) {
        let serial = self.state.advance();
        self.state.rtl.set(rtl);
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
            placement,
            geometry,
            boost_serial,
            builder,
            on_dismiss,
            after_open,
            on_failure: self.on_failure.clone(),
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
            view.dismiss_on_deactivation = !request.geometry.covers;
            view.light_dismiss = !request.geometry.covers;
            view.rests = false;
            view.cover = Cover::default();
            view.drawn_exit = None;
            view.solid_fill = None;
            view.placement = Some(request.placement.clone());
            view.boost_serial = request.boost_serial;
            view.prepare_show(request.geometry, window, cx);
            if let Some(init) = &request.after_open {
                init(view, window, cx);
            }
            if state.serial.get() == request.serial {
                state.shown.set(true);
                state.pending.set(false);
                let focus = !state.passive.get();
                hidden_popups::show(
                    window,
                    &request.placement,
                    request.window_size(),
                    focus,
                    cx,
                );
                if view.rests {
                    host.resting_popup_opened(window, focus);
                } else {
                    host.popup_visibility_changed(window, true);
                }
                if let Some(serial) = request.boost_serial {
                    log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} submitted native show, popup generation {}", request.serial);
                }
                host.trace_boost_popup(window, request.boost_serial);
                // A press outside a dialog's card does nothing.
                let light_dismiss = view.light_dismiss.then(|| crate::FlyoutLightDismiss {
                    card: request.geometry.card_bounds(),
                    dismiss: Rc::clone(&request.on_dismiss),
                });
                host.set_flyout_light_dismiss(window, light_dismiss);
                view.enter_dialog(window, cx);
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
                        if let Some(serial) = view.boost_serial {
                            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} native window requested close");
                        }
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
            let popup = match opened {
                Ok(popup) => popup,
                Err(error) => {
                    if let Some(serial) = request.boost_serial {
                        log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} native popup creation failed: {error}");
                    }
                    if state.serial.get() == request.serial {
                        state.pending.set(false);
                        if let Some(callback) = &request.on_failure {
                            callback(cx);
                        }
                    }
                    return;
                }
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
            if let Some(serial) = request.boost_serial {
                log::info!(target: "krypton_ui::popup_lifecycle",
                    "boost: serial {serial} discarding native popup generation {} (current {})",
                    request.serial, state.serial.get());
            }
            allow_close.set(true);
            drop(popup.update(cx, |_, window, _| window.remove_window()));
        });
    })
    .detach();
}

/// Whether `glyph` is one of the icon font's symbols instead of an emoji.
#[must_use]
pub(crate) fn is_icon_glyph(glyph: &str) -> bool {
    let mut chars = glyph.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(ch), None) if ('\u{E000}'..='\u{F8FF}').contains(&ch)
    )
}

/// The font family that has `glyph`, an icon symbol or a Unicode emoji cluster.
#[must_use]
pub(crate) fn glyph_font_family(glyph: &str, theme: &kr_ui::Theme) -> SharedString {
    if is_icon_glyph(glyph) {
        theme.typography.icon_family.clone()
    } else {
        theme.typography.emoji_family.clone()
    }
}

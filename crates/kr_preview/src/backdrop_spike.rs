//! Self-contained popup backdrop layering spike for `kr_preview`.
//!
//! Right-click anywhere in the preview window (including near the bottom/side
//! edge) to open a real owned `WS_POPUP` (`WindowKind::AnchoredPopup`) with:
//! - `topmost_direct_composition: true` and `WindowBackgroundAppearance::Transparent`,
//! - WinUI 3's exact expanded shadow margins (`(10, 2, 10, 18)` DIP, ceiled to
//!   physical pixels per `Popup.cpp:2189-2192`),
//! - `DWMWCP_DONOTROUND` + `DWMNCRP_DISABLED` (no DWM corners or DWM shadow),
//! - WinAppSDK 2.7.0 `DesktopAcrylicController` / `MicaController` clipped to
//!   the exact rounded content rect via `Windows.UI.Composition.RectangleClip`
//!   (`Popup.cpp:1970-1982`),
//! - WinUI 3's pre-rendered hollow nine-grid drop shadow (`DropShadowRecipe.h`)
//!   rasterized off-thread and cached by `(radius, depth, theme, scale)`,
//! - WinUI 3's shadow-margin click behaviour (pressing on the shadow margin
//!   light-dismisses the popup and consumes the click).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use crate::preview_shell::PreviewShell;
use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, AvailableSpace, Bounds, Context, Div, Element, ElementId,
    Entity, FocusHandle, FontWeight, GlobalElementId, InspectorElementId, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, Pixels, Point, Position, Render, Role,
    SharedString, Size, Style, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, point, px, rgb, rgba, size,
};
use kr_platform_win::winappsdk::{
    BackdropMaterial, BackdropSurface, PopupBackdropConfig, PopupContentRect,
    attach_popup_backdrop, is_xaml_dll_loaded, warm_up_if_needed,
};
use kr_ui::tokens::menus::{APP_MENU, MENU};
use kr_ui::{
    ActiveTheme as _, CornerStyle, MenuDensity, PopupShadowCache, PopupShadowDepth,
    PopupShadowInsets, PopupShadowSpec,
};

const MENU_CONTENT_WIDTH: f32 = 248.0;
const MENU_BORDER_DIP: f32 = 1.0;
const MENU_CHECK_WIDTH: f32 = 16.0;
// Exact WinUI 3 `FlyoutThemeMaxHeight` (`dxaml/xcp/dxaml/themes/generic.xaml:50, 11963`).
const FLYOUT_THEME_MAX_HEIGHT_DIP: f32 = 758.0;
const MENU_MIN_HEIGHT_DIP: f32 = 112.0;
const MENU_HEADER_HEIGHT_DIP: f32 = 24.0;
const MENU_ROW_HEIGHT_DIP: f32 = 28.0;
const MENU_BASE_SCROLL_ITEMS: usize = 4;
const MENU_TALL_SCROLL_ITEMS: usize = 16;
const MENU_SHADOW_DEPTH: PopupShadowDepth = PopupShadowDepth::Medium { tier: 0 };

/// Computes WinUI-equivalent `MenuFlyoutPresenter` max content height:
/// `min(FlyoutThemeMaxHeight (758 DIP), monitor work area - vertical shadow)`
/// (`FlyoutBase_partial.cpp:3383-3405`, `generic.xaml:11963`).
fn available_menu_max_height_dip(insets: PopupShadowInsets, window: &Window, cx: &App) -> f32 {
    let monitor_cap = window
        .display(cx)
        .map_or(FLYOUT_THEME_MAX_HEIGHT_DIP, |display| {
            let work_h = f32::from(display.visible_bounds().size.height);
            let vertical_shadow = f32::from(insets.vertical_dip());
            (work_h - vertical_shadow).max(MENU_MIN_HEIGHT_DIP)
        });
    FLYOUT_THEME_MAX_HEIGHT_DIP.min(monitor_cap)
}

/// Non-painting zero-size measurement element that runs GPUI/Taffy layout on
/// an off-tree menu card during `prepaint` and stores the resulting natural
/// `Size<Pixels>` without resizing windows, notifying entities, or mutating
/// globals.
struct MeasureMenuElement {
    content: AnyElement,
    width: Pixels,
    measured: Rc<Cell<Option<Size<Pixels>>>>,
}

impl MeasureMenuElement {
    fn new(content: AnyElement, width: Pixels, measured: Rc<Cell<Option<Size<Pixels>>>>) -> Self {
        Self {
            content,
            width,
            measured,
        }
    }
}

impl Element for MeasureMenuElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            position: Position::Absolute,
            size: size(px(0.0).into(), px(0.0).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let measured = self.content.layout_as_root(
            size(
                AvailableSpace::Definite(self.width),
                AvailableSpace::MinContent,
            ),
            window,
            cx,
        );
        self.measured.set(Some(measured));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

fn render_menu_section_header(label: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    let metrics = MenuDensity::Compact.metrics();
    div()
        .flex_none()
        .h(px(MENU_HEADER_HEIGHT_DIP))
        .flex()
        .items_center()
        .px(metrics.row_padding_inline)
        .pt(px(4.0))
        .text_size(metrics.font_size)
        .text_color(theme.palette.text_muted)
        .child(label)
}

fn render_menu_separator(cx: &App) -> Div {
    let theme = cx.theme();
    let metrics = MenuDensity::Compact.metrics();
    div()
        .flex_none()
        .my(metrics.separator_padding_block)
        .mx(metrics.separator_padding_inline)
        .h(px(1.0))
        .bg(theme.palette.separator)
}

fn render_menu_row_layout(label: SharedString, checked: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let metrics = MenuDensity::Compact.metrics();
    div()
        .flex_none()
        .h(px(MENU_ROW_HEIGHT_DIP))
        .flex()
        .flex_row()
        .items_center()
        .gap(metrics.icon_gap)
        .px(metrics.row_padding_inline)
        .rounded(APP_MENU.row_radius)
        .text_size(metrics.font_size)
        .text_color(theme.palette.text)
        .child(
            div()
                .w(px(MENU_CHECK_WIDTH))
                .flex_none()
                .text_color(theme.accent)
                .child(if checked { "✓" } else { "" }),
        )
        .child(div().flex_1().child(label))
}

/// Builds the exact non-interactive menu card tree for Taffy measurement before
/// creating or resizing the popup window, guaranteeing the measured natural
/// height matches the rendered popup card identically.
fn build_measure_menu_card(prefs: &SpikePrefs, tall: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let material = prefs.material.get();
    let corners = prefs.corners.get();
    let background = prefs.background.get();
    let show_shadows = prefs.show_shadows.get();
    let scroll_items = if tall {
        MENU_TALL_SCROLL_ITEMS
    } else {
        MENU_BASE_SCROLL_ITEMS
    };

    let mut scroll_rows = Vec::with_capacity(scroll_items);
    for index in 1..=scroll_items {
        let label = kr_i18n::t!("preview-backdrop-scroll-item", index = index);
        scroll_rows.push(render_menu_row_layout(label, false, cx));
    }

    div()
        .w(px(MENU_CONTENT_WIDTH))
        .flex()
        .flex_col()
        .p(MENU.padding)
        .border_1()
        .font_family(theme.typography.family.clone())
        .text_color(theme.palette.text)
        .child(render_menu_section_header(
            kr_i18n::t!("preview-backdrop-section-material"),
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-material-acrylic"),
            material == BackdropMaterial::AcrylicBase,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-material-acrylic-thin"),
            material == BackdropMaterial::AcrylicThin,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-material-mica"),
            material == BackdropMaterial::MicaBase,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-window-material-mica-alt"),
            material == BackdropMaterial::MicaAlt,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-material-solid"),
            material == BackdropMaterial::Solid,
            cx,
        ))
        .child(render_menu_separator(cx))
        .child(render_menu_section_header(
            kr_i18n::t!("preview-backdrop-section-corners"),
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-corner-square"),
            corners == CornerStyle::Square,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-corner-subtle"),
            corners == CornerStyle::Subtle,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-corner-rounded"),
            corners == CornerStyle::Rounded,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-corner-round"),
            corners == CornerStyle::Round,
            cx,
        ))
        .child(render_menu_separator(cx))
        .child(render_menu_section_header(
            kr_i18n::t!("preview-backdrop-section-background"),
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("preview-backdrop-background-pattern"),
            background == SpikeBackground::Pattern,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("preview-backdrop-background-plain"),
            background == SpikeBackground::Plain,
            cx,
        ))
        .child(render_menu_separator(cx))
        .child(render_menu_section_header(
            kr_i18n::t!("preview-backdrop-section-options"),
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("settings-show-shadows"),
            show_shadows,
            cx,
        ))
        .child(render_menu_row_layout(
            kr_i18n::t!("preview-backdrop-toggle-size"),
            tall,
            cx,
        ))
        .child(render_menu_separator(cx))
        .children(scroll_rows)
        .into_any_element()
}

// Matches `kr_shell::metrics` (`sidebar::DEFAULT_WIDTH` and `window::MARGIN`)
// so the spike pattern covers only the right-hand content pane.
const SIDEBAR_WIDTH_DIP: f32 = 186.0;
const CONTENT_MARGIN_DIP: f32 = 8.0;

// High-contrast test background palette (white, yellow, blue, red) so Acrylic
// blur and tint over colour transitions and large text are immediately visible.
const PATTERN_WHITE: u32 = 0xFF_FFFF;
const PATTERN_YELLOW: u32 = 0xFF_D600;
const PATTERN_BLUE: u32 = 0x00_66FF;
const PATTERN_RED: u32 = 0xE5_2929;
const PATTERN_INK_DARK: u32 = 0x11_1111;
const PATTERN_INK_LIGHT: u32 = 0xFF_FFFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpikeBackground {
    Pattern,
    Plain,
}

/// Persistent backdrop spike settings shared between the preview window and
/// each opened popup so repeated opens preserve the user's selected material,
/// corner style, test background, and shadow toggle.
struct SpikePrefs {
    material: Cell<BackdropMaterial>,
    corners: Cell<CornerStyle>,
    background: Cell<SpikeBackground>,
    show_shadows: Cell<bool>,
    open_count: Cell<u32>,
}

impl Default for SpikePrefs {
    fn default() -> Self {
        Self {
            material: Cell::new(BackdropMaterial::AcrylicBase),
            corners: Cell::new(CornerStyle::Rounded),
            background: Cell::new(SpikeBackground::Pattern),
            show_shadows: Cell::new(true),
            open_count: Cell::new(0),
        }
    }
}

impl SpikePrefs {
    fn resolved_corner_radius_dip(&self) -> f32 {
        self.corners.get().resolve(MENU.radius).into()
    }

    fn popup_config(&self) -> PopupBackdropConfig {
        PopupBackdropConfig {
            material: self.material.get(),
            frost: None,
            tint: None,
            glass: None,
            corner_radius_dip: self.resolved_corner_radius_dip(),
            border_thickness_dip: MENU_BORDER_DIP,
        }
    }

    fn shadow_spec(&self, scale_factor: f32, cx: &App) -> PopupShadowSpec {
        PopupShadowSpec {
            depth: MENU_SHADOW_DEPTH,
            corner_radius_dip: self.resolved_corner_radius_dip(),
            appearance: cx.theme().appearance,
            scale_factor,
        }
    }
}

fn content_rect_for_window(
    viewport_w: Pixels,
    viewport_h: Pixels,
    scale_factor: f32,
) -> (PopupShadowInsets, PopupContentRect) {
    let insets = PopupShadowInsets::for_depth(MENU_SHADOW_DEPTH, scale_factor);
    let total_w_px = round_px_i32(f32::from(viewport_w) * scale_factor);
    let total_h_px = round_px_i32(f32::from(viewport_h) * scale_factor);
    let left = i32::try_from(insets.left_px).unwrap_or(i32::MAX);
    let top = i32::try_from(insets.top_px).unwrap_or(i32::MAX);
    let horiz = i32::try_from(insets.left_px.saturating_add(insets.right_px)).unwrap_or(i32::MAX);
    let vert = i32::try_from(insets.top_px.saturating_add(insets.bottom_px)).unwrap_or(i32::MAX);
    let rect = PopupContentRect {
        x_px: left,
        y_px: top,
        width_px: total_w_px.saturating_sub(horiz).max(1),
        height_px: total_h_px.saturating_sub(vert).max(1),
    };
    (insets, rect)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "window pixel dimensions are small finite DIP*scale values"
)]
fn round_px_i32(value: f32) -> i32 {
    value.round() as i32
}

struct PendingPopupOpen {
    click_position: Point<Pixels>,
    opened_at: Instant,
    open_index: u32,
    measured: Rc<Cell<Option<Size<Pixels>>>>,
    defer_scheduled: bool,
}

/// Preview root view wrapping [`PreviewShell`] to drive the popup backdrop spike
/// without pulling platform-edge dependencies into `kr_shell`.
pub struct PreviewRoot {
    shell: Entity<PreviewShell>,
    prefs: Rc<SpikePrefs>,
    active_popup: Option<AnyWindowHandle>,
    pending_open: Option<PendingPopupOpen>,
    warm_up_scheduled: bool,
}

impl PreviewRoot {
    pub fn new(shell: Entity<PreviewShell>, window: &mut Window, cx: &Context<Self>) -> Self {
        cx.observe_window_appearance(window, |_this, window, cx| {
            kr_ui::update_appearance(window.appearance().into(), cx);
        })
        .detach();

        Self {
            shell,
            prefs: Rc::new(SpikePrefs::default()),
            active_popup: None,
            pending_open: None,
            warm_up_scheduled: false,
        }
    }

    fn close_active_popup(&mut self, cx: &mut Context<Self>) {
        self.pending_open = None;
        if let Some(handle) = self.active_popup.take() {
            drop(cx.update_window(handle, |_, window, _| {
                window.remove_window();
            }));
        }
    }

    /// Starts opening the popup by measuring its exact Taffy content height on
    /// `PreviewRoot`'s current frame before creating the `AnchoredPopup` window,
    /// matching WinUI's measure-before-show contract so the popup's very first
    /// presented frame already has its final size and backdrop content rect.
    fn request_spike_popup(&mut self, click_position: Point<Pixels>, cx: &mut Context<Self>) {
        self.close_active_popup(cx);
        let open_index = self.prefs.open_count.get().saturating_add(1);
        self.prefs.open_count.set(open_index);
        self.pending_open = Some(PendingPopupOpen {
            click_position,
            opened_at: Instant::now(),
            open_index,
            measured: Rc::new(Cell::new(None)),
            defer_scheduled: false,
        });
        cx.notify();
    }

    fn finish_pending_open(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_open.take() else {
            return;
        };
        let Some(measured_size) = pending.measured.get() else {
            return;
        };

        let click_position = pending.click_position;
        let open_index = pending.open_index;
        let opened_at = pending.opened_at;
        let parent = window.window_handle();
        let scale = window.scale_factor();
        let insets = PopupShadowInsets::for_depth(MENU_SHADOW_DEPTH, scale);
        let prefs = self.prefs.clone();
        let config = prefs.popup_config();

        let natural_card_h = f32::from(measured_size.height);
        let max_content_h = available_menu_max_height_dip(insets, window, cx);
        let content_h = natural_card_h.min(max_content_h);
        let scrolling = natural_card_h > max_content_h + 0.5;
        let total_w = px(MENU_CONTENT_WIDTH) + insets.horizontal_dip();
        let total_h = px(content_h) + insets.vertical_dip();
        let desired_total_size = size(total_w, total_h);

        // Match WinUI 3's point-positioned `MenuFlyout` rule
        // (`FlyoutBase_partial.cpp:2820-2846, 3258-3665`, `Popup.cpp:2189-2192`):
        // prefer right and below the click point; flip left or above only when
        // flipping fits or overflows the work area less than the preferred side;
        // then slide/clamp within the monitor work area keeping both card and
        // shadow margins inside `rcWork`.
        let screen_pt = window.bounds().origin + click_position;
        let work_opt = window.display(cx).map(|display| display.visible_bounds());
        let (flip_x, flip_y) = work_opt.map_or((false, false), |work| {
            let right_overflow = (screen_pt.x + px(MENU_CONTENT_WIDTH) + insets.right_dip()
                - work.right())
            .max(px(0.0));
            let left_overflow = (work.left()
                - (screen_pt.x - px(MENU_CONTENT_WIDTH) - insets.left_dip()))
            .max(px(0.0));
            let below_overflow =
                (screen_pt.y + px(content_h) + insets.bottom_dip() - work.bottom()).max(px(0.0));
            let above_overflow =
                (work.top() - (screen_pt.y - px(content_h) - insets.top_dip())).max(px(0.0));

            let fx = right_overflow > px(0.0)
                && (left_overflow == px(0.0) || left_overflow < right_overflow);
            let fy = below_overflow > px(0.0)
                && (above_overflow == px(0.0) || above_overflow < below_overflow);
            (fx, fy)
        });

        log::info!(
            "backdrop_spike: open #{open_index} measured before show \
             (natural_card_h={natural_card_h:.1}, max_card_h={max_content_h:.1}, \
             desired_card_h={content_h:.1}, desired_total={:.1}x{:.1}, scrolling={scrolling}, \
             flip_x={flip_x}, flip_y={flip_y}, screen_pt={screen_pt:?}, work_area={work_opt:?})",
            f32::from(total_w),
            f32::from(total_h),
        );

        let (anchor, gravity, offset) = match (flip_x, flip_y) {
            (false, false) => (
                PopupAnchor::TopLeft,
                PopupGravity::BottomRight,
                point(-insets.left_dip(), -insets.top_dip()),
            ),
            (true, false) => (
                PopupAnchor::TopRight,
                PopupGravity::BottomLeft,
                point(insets.right_dip(), -insets.top_dip()),
            ),
            (false, true) => (
                PopupAnchor::BottomLeft,
                PopupGravity::TopRight,
                point(-insets.left_dip(), insets.bottom_dip()),
            ),
            (true, true) => (
                PopupAnchor::BottomRight,
                PopupGravity::TopLeft,
                point(insets.right_dip(), insets.bottom_dip()),
            ),
        };

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                desired_total_size,
            ))),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::AnchoredPopup(PopupOptions {
                parent,
                anchor_rect: Bounds::new(click_position, size(px(0.), px(0.))),
                anchor,
                gravity,
                offset,
                constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
                    | PopupConstraintAdjustment::SLIDE_Y
                    | PopupConstraintAdjustment::RESIZE_X
                    | PopupConstraintAdjustment::RESIZE_Y,
                grab: true,
            }),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..Default::default()
        };

        let weak_root = cx.weak_entity();
        let init = SpikePopupInit {
            prefs,
            config,
            open_index,
            opened_at,
            desired_total_size,
            weak_root,
        };
        let open_task = cx.open_window(options, move |popup_window, cx| {
            cx.new(|cx| BackdropSpikePopup::new(init, popup_window, cx))
        });

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                drop(this.update(cx, |root, _| {
                    root.active_popup = Some(handle.into());
                }));
            }
            Err(error) => {
                log::error!("backdrop_spike: failed to open anchored popup: {error:?}");
            }
        })
        .detach();
    }
}

impl Render for PreviewRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.warm_up_scheduled {
            self.warm_up_scheduled = true;
            let material = self.prefs.material.get();
            let shadow_spec = self.prefs.shadow_spec(window.scale_factor(), cx);
            // Schedule WinAppSDK bootstrap and default shadow nine-grid
            // rasterization strictly after the first frame presents so cold
            // launch pays zero cost while the first menu open hits warm caches.
            window.on_next_frame(move |_window, cx| {
                warm_up_if_needed(material, cx);
                PopupShadowCache::warm_up(shadow_spec, cx);
            });
        }

        let measure_element = if let Some(pending) = &mut self.pending_open {
            if !pending.defer_scheduled {
                pending.defer_scheduled = true;
                let weak_self = cx.weak_entity();
                window.defer(cx, move |window, cx| {
                    drop(weak_self.update(cx, |root, cx| {
                        root.finish_pending_open(window, cx);
                    }));
                });
            }
            Some(MeasureMenuElement::new(
                build_measure_menu_card(&self.prefs, false, cx),
                px(MENU_CONTENT_WIDTH),
                pending.measured.clone(),
            ))
        } else {
            None
        };

        div()
            .id("preview-root")
            .relative()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, cx| {
                    this.close_active_popup(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    this.request_spike_popup(event.position, cx);
                }),
            )
            .child(self.shell.clone())
            .when(
                self.prefs.background.get() == SpikeBackground::Pattern,
                |root| root.child(Self::render_test_background(cx)),
            )
            .when_some(measure_element, ParentElement::child)
    }
}

impl PreviewRoot {
    fn render_pattern_tile(
        bg_hex: u32,
        ink_hex: u32,
        text_size_px: f32,
        label: SharedString,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .h_full()
            .bg(rgb(bg_hex))
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.0))
            .text_size(px(text_size_px))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(ink_hex))
            .child(label)
    }

    fn render_test_background(cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let heading = kr_i18n::t!("preview-backdrop-pattern-heading");
        let subhead = kr_i18n::t!("preview-backdrop-pattern-subhead");

        div()
            .id("backdrop-spike-pattern")
            .absolute()
            .left(px(SIDEBAR_WIDTH_DIP))
            .top(px(CONTENT_MARGIN_DIP))
            .right(px(CONTENT_MARGIN_DIP))
            .bottom(px(CONTENT_MARGIN_DIP))
            .rounded(theme.radii.card)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(Self::render_pattern_tile(
                        PATTERN_WHITE,
                        PATTERN_INK_DARK,
                        30.0,
                        heading.clone(),
                    ))
                    .child(Self::render_pattern_tile(
                        PATTERN_BLUE,
                        PATTERN_INK_LIGHT,
                        24.0,
                        subhead.clone(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(Self::render_pattern_tile(
                        PATTERN_YELLOW,
                        PATTERN_INK_DARK,
                        24.0,
                        subhead.clone(),
                    ))
                    .child(Self::render_pattern_tile(
                        PATTERN_RED,
                        PATTERN_INK_LIGHT,
                        30.0,
                        heading.clone(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(Self::render_pattern_tile(
                        PATTERN_BLUE,
                        PATTERN_INK_LIGHT,
                        30.0,
                        heading.clone(),
                    ))
                    .child(Self::render_pattern_tile(
                        PATTERN_WHITE,
                        PATTERN_INK_DARK,
                        24.0,
                        subhead.clone(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(Self::render_pattern_tile(
                        PATTERN_RED,
                        PATTERN_INK_LIGHT,
                        24.0,
                        subhead,
                    ))
                    .child(Self::render_pattern_tile(
                        PATTERN_YELLOW,
                        PATTERN_INK_DARK,
                        30.0,
                        heading,
                    )),
            )
    }
}

struct PendingPopupResize {
    measured: Rc<Cell<Option<Size<Pixels>>>>,
    defer_scheduled: bool,
}

struct BackdropSpikePopup {
    prefs: Rc<SpikePrefs>,
    backdrop: BackdropSurface,
    focus_handle: FocusHandle,
    tall: bool,
    open_index: u32,
    opened_at: Instant,
    first_render_at: Cell<Option<Instant>>,
    first_frame_backdrop_active: Cell<Option<bool>>,
    logged_show_to_brush: Cell<bool>,
    pending_resize: Option<PendingPopupResize>,
    weak_root: gpui::WeakEntity<PreviewRoot>,
}

struct SpikePopupInit {
    prefs: Rc<SpikePrefs>,
    config: PopupBackdropConfig,
    open_index: u32,
    opened_at: Instant,
    desired_total_size: Size<Pixels>,
    weak_root: gpui::WeakEntity<PreviewRoot>,
}

impl BackdropSpikePopup {
    fn new(init: SpikePopupInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let SpikePopupInit {
            prefs,
            config,
            open_index,
            opened_at,
            desired_total_size,
            weak_root,
        } = init;
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let (_, content_rect) = content_rect_for_window(viewport.width, viewport.height, scale);
        let backdrop = attach_popup_backdrop(window, content_rect, config, cx);
        let show_shadows = prefs.show_shadows.get();

        let weak_self = cx.weak_entity();
        backdrop.set_on_change(move |cx| {
            drop(weak_self.update(cx, |this, cx| {
                if this.backdrop.is_backdrop_active() && !this.logged_show_to_brush.get() {
                    this.logged_show_to_brush.set(true);
                    let open_to_brush_ms = this
                        .backdrop
                        .brush_applied_elapsed_from(this.opened_at)
                        .unwrap_or(0.0);
                    if let Some(shown_at) = this.first_render_at.get() {
                        let show_to_brush_ms = this
                            .backdrop
                            .brush_applied_elapsed_from(shown_at)
                            .unwrap_or(0.0);
                        log::info!(
                            "backdrop_spike: open #{} brush applied after first render \
                             (show_to_brush_ms={show_to_brush_ms:.2}, open_to_brush_ms={open_to_brush_ms:.2})",
                            this.open_index,
                        );
                    } else {
                        log::info!(
                            "backdrop_spike: open #{} brush applied before first render \
                             (open_to_brush_ms={open_to_brush_ms:.2})",
                            this.open_index,
                        );
                    }
                }
                cx.notify();
            }));
        });

        // `observe_window_bounds` fires when `WM_SIZE` commits so GPUI's
        // viewport and WinAppSDK's `SpriteVisual` + `RectangleClip` always
        // resize on the same frame without disagreeing across async `SetWindowPos`.
        cx.observe_window_bounds(window, |this, window, cx| {
            this.sync_backdrop_size(window);
            cx.notify();
        })
        .detach();

        let weak_self = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let elapsed_ms = opened_at.elapsed().as_secs_f64() * 1000.0;
            let first_viewport = window.viewport_size();
            let (first_frame_active, active_now, show_to_brush_ms) = weak_self
                .read_with(cx, |this, _| {
                    let first_active = this
                        .first_frame_backdrop_active
                        .get()
                        .unwrap_or_else(|| this.backdrop.is_backdrop_active());
                    let now_active = this.backdrop.is_backdrop_active();
                    let brush_ms = this
                        .first_render_at
                        .get()
                        .and_then(|t| this.backdrop.brush_applied_elapsed_from(t));
                    (first_active, now_active, brush_ms)
                })
                .unwrap_or((false, false, None));
            let brush_label = match show_to_brush_ms {
                Some(ms) => format!("{ms:.2}"),
                None => "pending".to_owned(),
            };
            log::info!(
                "backdrop_spike: open #{open_index} first frame in {elapsed_ms:.2} ms \
                 (material={:?}, corners={:.1}dip, shadows={}, scale={:.2}, \
                 first_viewport={:.1}x{:.1}, desired_size={:.1}x{:.1}, window_bounds={:?}, \
                 backdrop_active={}, backdrop_active_now={}, show_to_brush_ms={}, xaml_loaded={})",
                config.material,
                config.corner_radius_dip,
                show_shadows,
                scale,
                f32::from(first_viewport.width),
                f32::from(first_viewport.height),
                f32::from(desired_total_size.width),
                f32::from(desired_total_size.height),
                window.bounds(),
                first_frame_active,
                active_now,
                brush_label,
                is_xaml_dll_loaded(),
            );
        });

        Self {
            prefs,
            backdrop,
            focus_handle,
            tall: false,
            open_index,
            opened_at,
            first_render_at: Cell::new(None),
            first_frame_backdrop_active: Cell::new(None),
            logged_show_to_brush: Cell::new(false),
            pending_resize: None,
            weak_root,
        }
    }

    fn sync_backdrop_size(&self, window: &Window) {
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let (_, content_rect) = content_rect_for_window(viewport.width, viewport.height, scale);
        self.backdrop.set_content_rect(content_rect, scale);
    }

    fn apply_prefs(&self, cx: &mut Context<Self>) {
        let material = self.prefs.material.get();
        if material.uses_winappsdk() {
            warm_up_if_needed(material, cx);
        }
        let config = self.prefs.popup_config();
        self.backdrop.set_config(config, cx);
        cx.notify();
    }

    fn set_material(&self, material: BackdropMaterial, cx: &mut Context<Self>) {
        self.prefs.material.set(material);
        self.apply_prefs(cx);
    }

    fn set_corners(&self, corners: CornerStyle, cx: &mut Context<Self>) {
        self.prefs.corners.set(corners);
        self.apply_prefs(cx);
    }

    fn set_background(&self, background: SpikeBackground, cx: &mut Context<Self>) {
        self.prefs.background.set(background);
        drop(self.weak_root.update(cx, |_, cx| cx.notify()));
        cx.notify();
    }

    fn toggle_shadows(&self, cx: &mut Context<Self>) {
        self.prefs.show_shadows.set(!self.prefs.show_shadows.get());
        self.apply_prefs(cx);
    }

    fn toggle_tall(&mut self, cx: &mut Context<Self>) {
        self.tall = !self.tall;
        // Measure the toggled menu card cleanly via `MeasureMenuElement` and
        // apply `window.resize` in `window.defer`, keeping prepaint side-effect
        // free and avoiding any hardcoded height arithmetic.
        self.pending_resize = Some(PendingPopupResize {
            measured: Rc::new(Cell::new(None)),
            defer_scheduled: false,
        });
        cx.notify();
    }

    fn finish_pending_resize(&mut self, window: &mut Window, cx: &Context<Self>) {
        let Some(pending) = self.pending_resize.take() else {
            return;
        };
        let Some(measured_size) = pending.measured.get() else {
            return;
        };
        let scale = window.scale_factor();
        let insets = PopupShadowInsets::for_depth(MENU_SHADOW_DEPTH, scale);
        let natural_card_h = f32::from(measured_size.height);
        let max_content_h = available_menu_max_height_dip(insets, window, cx);
        let desired_card_h = natural_card_h.min(max_content_h);
        let total_w = px(MENU_CONTENT_WIDTH) + insets.horizontal_dip();
        let total_h = px(desired_card_h) + insets.vertical_dip();
        window.resize(size(total_w, total_h));
    }

    fn dismiss(&self, window: &mut Window, cx: &mut Context<Self>) {
        drop(self.weak_root.update(cx, |root, _| {
            root.active_popup = None;
        }));
        window.remove_window();
    }

    fn render_section_header(label: SharedString, cx: &Context<Self>) -> impl IntoElement {
        render_menu_section_header(label, cx)
    }

    fn render_separator(cx: &Context<Self>) -> impl IntoElement {
        render_menu_separator(cx)
    }

    fn render_row<F>(
        id: &'static str,
        label: SharedString,
        checked: bool,
        on_click: F,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<F>
    where
        F: Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    {
        let theme = cx.theme();
        let hover_bg = theme.palette.button_hover;
        let active_bg = theme.palette.button_pressed;

        render_menu_row_layout(label.clone(), checked, cx)
            .id(id)
            .role(Role::MenuItem)
            .aria_label(label)
            .hover(move |style| style.bg(hover_bg))
            .active(move |style| style.bg(active_bg))
            .on_click(cx.listener(move |this, _, window, cx| {
                on_click(this, window, cx);
            }))
    }
}

impl Render for BackdropSpikePopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let insets = PopupShadowInsets::for_depth(MENU_SHADOW_DEPTH, scale);
        let material = self.prefs.material.get();
        let corners = self.prefs.corners.get();
        let background = self.prefs.background.get();
        let show_shadows = self.prefs.show_shadows.get();
        let high_contrast = cx.theme().system.high_contrast;
        let corner_radius = corners.resolve(MENU.radius);

        let backdrop_active_now = self.backdrop.is_backdrop_active();
        if self.first_render_at.get().is_none() {
            let now = Instant::now();
            self.first_render_at.set(Some(now));
            self.first_frame_backdrop_active
                .set(Some(backdrop_active_now));
            if backdrop_active_now && !self.logged_show_to_brush.get() {
                self.logged_show_to_brush.set(true);
                let open_to_brush_ms = self
                    .backdrop
                    .brush_applied_elapsed_from(self.opened_at)
                    .unwrap_or(0.0);
                log::info!(
                    "backdrop_spike: open #{} brush already active on first render \
                     (open_to_brush_ms={open_to_brush_ms:.2})",
                    self.open_index,
                );
            }
        }

        // WinUI disables ThemeShadow in High Contrast (`HWCompNodeWinRT.cpp:4100-4104`)
        // and when `IsDefaultShadowEnabled(false)` (`menu_presenter.cpp:526`).
        let shadow_grid = if show_shadows && !high_contrast {
            let spec = self.prefs.shadow_spec(scale, cx);
            let weak_self = cx.weak_entity();
            PopupShadowCache::get_or_request(spec, cx, move |cx| {
                drop(weak_self.update(cx, |_, cx| cx.notify()));
            })
        } else {
            None
        };

        let theme = cx.theme();

        // Match WinUI / KryptonUI `MenuFlyoutPresenter`: keep the card
        // background transparent (`Color{}`) whenever a system backdrop is
        // configured (including while its brush arrives asynchronously, so there
        // is never a flash from opaque `#1F1F1F`). Paint the opaque surface
        // only in Solid, High Contrast, or session fallback modes.
        let surface_bg = if self.backdrop.expects_backdrop(cx) {
            rgba(0x0000_0000)
        } else if high_contrast {
            theme.palette.window_background
        } else {
            theme.menu.background
        };

        let border_color = theme.menu.border;
        let text_color = theme.palette.text;
        let font_family = theme.typography.family.clone();
        let scroll_items = if self.tall {
            MENU_TALL_SCROLL_ITEMS
        } else {
            MENU_BASE_SCROLL_ITEMS
        };

        let mut scroll_rows = Vec::with_capacity(scroll_items);
        for index in 1..=scroll_items {
            let label = kr_i18n::t!("preview-backdrop-scroll-item", index = index);
            let id = match index {
                1 => "spike-scroll-1",
                2 => "spike-scroll-2",
                3 => "spike-scroll-3",
                4 => "spike-scroll-4",
                5 => "spike-scroll-5",
                6 => "spike-scroll-6",
                7 => "spike-scroll-7",
                8 => "spike-scroll-8",
                9 => "spike-scroll-9",
                10 => "spike-scroll-10",
                11 => "spike-scroll-11",
                12 => "spike-scroll-12",
                13 => "spike-scroll-13",
                14 => "spike-scroll-14",
                15 => "spike-scroll-15",
                _ => "spike-scroll-16",
            };
            scroll_rows.push(Self::render_row(
                id,
                label,
                false,
                |this, window, cx| this.dismiss(window, cx),
                cx,
            ));
        }

        let resize_measure = if let Some(pending) = &mut self.pending_resize {
            if !pending.defer_scheduled {
                pending.defer_scheduled = true;
                let weak_self = cx.weak_entity();
                window.defer(cx, move |window, cx| {
                    drop(weak_self.update(cx, |popup, cx| {
                        popup.finish_pending_resize(window, cx);
                    }));
                });
            }
            Some(MeasureMenuElement::new(
                build_measure_menu_card(&self.prefs, self.tall, cx),
                px(MENU_CONTENT_WIDTH),
                pending.measured.clone(),
            ))
        } else {
            None
        };

        // Outer host covers the shadow-expanded HWND. Pressing anywhere in the
        // shadow margin (outside the content card) light-dismisses the popup
        // and consumes the click, matching WinUI's `PointerInputProcessor.cpp:1152-1172`.
        div()
            .id("backdrop-spike-host")
            .relative()
            .size_full()
            .pl(insets.left_dip())
            .pt(insets.top_dip())
            .pr(insets.right_dip())
            .pb(insets.bottom_dip())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.dismiss(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _, window, cx| {
                    this.dismiss(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    this.dismiss(window, cx);
                }),
            )
            .when_some(shadow_grid, |host, grid| host.child(grid.render_layer()))
            .when_some(resize_measure, ParentElement::child)
            .child(
                // Matches `MenuFlyoutPresenter` (`menu_presenter.cpp:554-576`,
                // `generic.xaml:11971-11993`): the rounded bordered card holds
                // the padding, while an inner `ScrollViewer` scrolls overflowing
                // items inside the card so bottom border & corners stay intact.
                div()
                    .id("backdrop-spike-menu")
                    .role(Role::Menu)
                    .aria_label(kr_i18n::t!("preview-backdrop-menu"))
                    .track_focus(&self.focus_handle)
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(MENU.padding)
                    .bg(surface_bg)
                    .border_1()
                    .border_color(border_color)
                    .rounded(corner_radius)
                    .overflow_hidden()
                    .font_family(font_family)
                    .text_color(text_color)
                    // Stop presses inside the content card from bubbling to the
                    // shadow-margin light-dismiss handler on the outer host.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            this.dismiss(window, cx);
                        }
                    }))
                    .child(
                        div()
                            .id("backdrop-spike-scroll")
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .id("backdrop-spike-items")
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .child(Self::render_section_header(
                                        kr_i18n::t!("preview-backdrop-section-material"),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-mat-acrylic",
                                        kr_i18n::t!("settings-material-acrylic"),
                                        material == BackdropMaterial::AcrylicBase,
                                        |this, _, cx| {
                                            this.set_material(BackdropMaterial::AcrylicBase, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-mat-acrylic-thin",
                                        kr_i18n::t!("settings-material-acrylic-thin"),
                                        material == BackdropMaterial::AcrylicThin,
                                        |this, _, cx| {
                                            this.set_material(BackdropMaterial::AcrylicThin, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-mat-mica",
                                        kr_i18n::t!("settings-material-mica"),
                                        material == BackdropMaterial::MicaBase,
                                        |this, _, cx| {
                                            this.set_material(BackdropMaterial::MicaBase, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-mat-mica-alt",
                                        kr_i18n::t!("settings-window-material-mica-alt"),
                                        material == BackdropMaterial::MicaAlt,
                                        |this, _, cx| {
                                            this.set_material(BackdropMaterial::MicaAlt, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-mat-solid",
                                        kr_i18n::t!("settings-material-solid"),
                                        material == BackdropMaterial::Solid,
                                        |this, _, cx| {
                                            this.set_material(BackdropMaterial::Solid, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_separator(cx))
                                    .child(Self::render_section_header(
                                        kr_i18n::t!("preview-backdrop-section-corners"),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-corner-square",
                                        kr_i18n::t!("settings-corner-square"),
                                        corners == CornerStyle::Square,
                                        |this, _, cx| this.set_corners(CornerStyle::Square, cx),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-corner-subtle",
                                        kr_i18n::t!("settings-corner-subtle"),
                                        corners == CornerStyle::Subtle,
                                        |this, _, cx| this.set_corners(CornerStyle::Subtle, cx),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-corner-rounded",
                                        kr_i18n::t!("settings-corner-rounded"),
                                        corners == CornerStyle::Rounded,
                                        |this, _, cx| this.set_corners(CornerStyle::Rounded, cx),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-corner-round",
                                        kr_i18n::t!("settings-corner-round"),
                                        corners == CornerStyle::Round,
                                        |this, _, cx| this.set_corners(CornerStyle::Round, cx),
                                        cx,
                                    ))
                                    .child(Self::render_separator(cx))
                                    .child(Self::render_section_header(
                                        kr_i18n::t!("preview-backdrop-section-background"),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-bg-pattern",
                                        kr_i18n::t!("preview-backdrop-background-pattern"),
                                        background == SpikeBackground::Pattern,
                                        |this, _, cx| {
                                            this.set_background(SpikeBackground::Pattern, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-bg-plain",
                                        kr_i18n::t!("preview-backdrop-background-plain"),
                                        background == SpikeBackground::Plain,
                                        |this, _, cx| {
                                            this.set_background(SpikeBackground::Plain, cx);
                                        },
                                        cx,
                                    ))
                                    .child(Self::render_separator(cx))
                                    .child(Self::render_section_header(
                                        kr_i18n::t!("preview-backdrop-section-options"),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-toggle-shadows",
                                        kr_i18n::t!("settings-show-shadows"),
                                        show_shadows,
                                        |this, _, cx| this.toggle_shadows(cx),
                                        cx,
                                    ))
                                    .child(Self::render_row(
                                        "spike-toggle-size",
                                        kr_i18n::t!("preview-backdrop-toggle-size"),
                                        self.tall,
                                        |this, _, cx| this.toggle_tall(cx),
                                        cx,
                                    ))
                                    .child(Self::render_separator(cx))
                                    .children(scroll_rows),
                            ),
                    ),
            )
    }
}

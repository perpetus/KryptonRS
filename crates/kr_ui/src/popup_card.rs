//! Framing, placement and rendering for owned Menu-material popup cards.

use crate::{
    ActiveTheme as _, PopupShadowCache, PopupShadowDepth, PopupShadowInsets, PopupShadowSpec,
    layout_rounding::round_layout_at,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Entity, IntoElement, Pixels, Render, Rgba, Size,
    Task, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};

const SHADOW_DEPTH: PopupShadowDepth = PopupShadowDepth::Medium { tier: 0 };

/// The card and shadow margins of one dropdown window, in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropdownFrame {
    card: Size<Pixels>,
    border: Pixels,
    padding: Pixels,
    insets: PopupShadowInsets,
    show_shadows: bool,
}

impl DropdownFrame {
    /// The frame around `content` at the parent window's `scale`.
    pub fn new(content: Size<Pixels>, scale: f32, cx: &App) -> Self {
        let theme = cx.theme();
        let scale = scale.max(0.5);
        let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
        let insets = if show_shadows {
            PopupShadowInsets::for_depth(SHADOW_DEPTH, scale)
        } else {
            PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale,
            }
        };
        let border = round_layout_at(theme.sizes.menu.border_width, scale);
        let padding = theme.sizes.menu.padding;
        let chrome = 2.0 * (padding + border);
        Self {
            card: size(content.width + chrome, content.height + chrome),
            border,
            padding,
            insets,
            show_shadows,
        }
    }

    /// Lets the content reach the card's border.
    #[must_use]
    pub fn without_padding(mut self) -> Self {
        let padding = std::mem::take(&mut self.padding) * 2.0;
        self.card = size(self.card.width - padding, self.card.height - padding);
        self
    }

    fn window_size(&self) -> Size<Pixels> {
        let insets = self.insets;
        size(
            self.card.width + insets.left_dip() + insets.right_dip(),
            self.card.height + insets.top_dip() + insets.bottom_dip(),
        )
    }

    /// The card inside the window; the shadow margins pass input through.
    pub fn card_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(self.insets.left_dip(), self.insets.top_dip()),
            self.card,
        )
    }

    /// The card's device-rounded border width.
    pub fn border(&self) -> Pixels {
        self.border
    }
}

/// Opens a non-activating dropdown below `anchor_rect`, its card's right edge
/// on the anchor's right edge.
pub fn open_dropdown<V: 'static + Render>(
    parent: AnyWindowHandle,
    anchor_rect: Bounds<Pixels>,
    frame: DropdownFrame,
    keyboard: bool,
    cx: &mut App,
    create: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<gpui::Result<WindowHandle<V>>> {
    let placement = PopupOptions {
        parent,
        anchor_rect,
        anchor: PopupAnchor::BottomRight,
        gravity: PopupGravity::BottomLeft,
        constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::FLIP_Y,
        offset: point(frame.insets.right_dip(), -frame.insets.top_dip()),
        grab: keyboard,
    };
    open_anchored_dropdown(placement, frame, cx, create)
}

/// Opens an interactive Menu card `gap` below `anchor_rect`, centred on it.
pub fn open_centered_dropdown<V: 'static + Render>(
    parent: AnyWindowHandle,
    anchor_rect: Bounds<Pixels>,
    gap: Pixels,
    frame: DropdownFrame,
    cx: &mut App,
    create: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<gpui::Result<WindowHandle<V>>> {
    let sides = frame.insets.right_dip() - frame.insets.left_dip();
    let placement = PopupOptions {
        parent,
        anchor_rect,
        anchor: PopupAnchor::Bottom,
        gravity: PopupGravity::Bottom,
        constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::FLIP_Y,
        offset: point(sides / 2.0, gap - frame.insets.top_dip()),
        grab: true,
    };
    open_anchored_dropdown(placement, frame, cx, create)
}

/// Opens an interactive Menu card at the pointer.
pub fn open_pointer_dropdown<V: 'static + Render>(
    parent: AnyWindowHandle,
    position: gpui::Point<Pixels>,
    frame: DropdownFrame,
    cx: &mut App,
    create: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<gpui::Result<WindowHandle<V>>> {
    let placement = PopupOptions {
        parent,
        anchor_rect: Bounds::new(position, size(px(0.0), px(0.0))),
        anchor: PopupAnchor::TopLeft,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::FLIP_Y
            | PopupConstraintAdjustment::SLIDE_Y,
        offset: point(-frame.insets.left_dip(), -frame.insets.top_dip()),
        grab: true,
    };
    open_anchored_dropdown(placement, frame, cx, create)
}

fn open_anchored_dropdown<V: 'static + Render>(
    placement: PopupOptions,
    frame: DropdownFrame,
    cx: &mut App,
    create: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<gpui::Result<WindowHandle<V>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            frame.window_size(),
        ))),
        titlebar: None,
        focus: placement.grab,
        kind: WindowKind::AnchoredPopup(placement),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // The menu backdrop takes the bottom composition slot.
        topmost_direct_composition: true,
        ..WindowOptions::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_anchored_popup_hit_bounds(Some(frame.card_bounds()));
        create(window, cx)
    })
}

/// The card fill: clear over a live backdrop, else the Menu background.
fn card_fill(backdrop: bool, cx: &App) -> Rgba {
    let theme = cx.theme();
    if !theme.system.high_contrast && backdrop {
        gpui::transparent_black().into()
    } else {
        theme.menu.background
    }
}

/// The dropdown's shadow and card around `content`, which fills the card's
/// padded area.
pub fn render_dropdown(
    frame: DropdownFrame,
    backdrop: bool,
    content: impl IntoElement,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let shadow = if frame.show_shadows {
        let spec = PopupShadowSpec {
            depth: SHADOW_DEPTH,
            corner_radius_dip: f32::from(cx.theme().resolve_radius(cx.theme().sizes.menu.radius)),
            appearance: cx.theme().appearance,
            scale_factor: window.scale_factor(),
        };
        let popup = window.window_handle();
        PopupShadowCache::get_or_request(spec, cx, move |cx| {
            let _updated = cx.update_window(popup, |_, window, _| window.refresh());
        })
    } else {
        None
    };
    let theme = cx.theme();
    let card = div()
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .w(frame.card.width)
        .h(frame.card.height)
        .overflow_hidden()
        .rounded(theme.resolve_radius(theme.sizes.menu.radius))
        .text_color(theme.palette.text)
        .bg(card_fill(backdrop, cx))
        .shadow(theme.surface_shadows(Vec::new()))
        .border(frame.border)
        .border_color(theme.menu.border)
        .p(frame.padding)
        .child(content);
    let insets = frame.insets;
    div()
        .relative()
        .size_full()
        .pl(insets.left_dip())
        .pt(insets.top_dip())
        .pr(insets.right_dip())
        .pb(insets.bottom_dip())
        .when_some(shadow, |root, grid| {
            root.child(div().absolute().inset_0().child(grid.render_layer()))
        })
        .child(card)
        .into_any_element()
}

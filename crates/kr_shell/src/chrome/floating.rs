//! Rounded clipped overlay wrapper for compact floating chrome
//! (ported from `floating_chrome.cpp:41-239`).
//!
//! Renders an opaque theme-coloured floor beneath the surface (`FloorColor`,
//! `floating_chrome.cpp:41-50`) unless the window's material is there, clips to `compact.radius` (`6` DIP, resolved
//! through `CornerStyle`, unless `flush`), draws `compact.border_width` (`1` DIP)
//! border (`compact.border` dark / `compact.light_border` light), and applies
//! KryptonUI's compact drop shadow (`shadow_blur = 16` DIP composition radius,
//! `shadow_offset = 3` DIP) when `show_shadows && !high_contrast`.

use gpui::prelude::*;
use gpui::{AnyElement, App, BoxShadow, IntoElement, Pixels, RenderOnce, Window, div, point, px};
use kr_core::core::geometry::Rect;
use kr_ui::{
    ActiveTheme as _, Appearance, PopupShadowCache, PopupShadowDepth, PopupShadowSpec, Theme,
    tokens::chrome::COMPACT,
};

use super::reveal_material::BarFill;

/// Where a bar lies in its island, which holds its shadow too.
pub(crate) const fn bar_in_island(surface: Rect, island: Rect) -> Rect {
    let left = (surface.x - island.x).max(0.0);
    let top = (surface.y - island.y).max(0.0);
    let right = (island.right() - surface.right()).max(0.0);
    let bottom = (island.bottom() - surface.bottom()).max(0.0);
    Rect {
        x: 0.0,
        y: 0.0,
        width: island.width,
        height: island.height,
    }
    .inset_edges(left, top, right, bottom)
}

/// The corners of a bar, which are square where it meets the window's edges.
pub(crate) fn bar_radius(flush: bool, theme: &Theme) -> Pixels {
    if flush {
        px(0.0)
    } else {
        theme.resolve_radius(COMPACT.radius)
    }
}

/// Floating chrome wrapper around a compact reveal surface (`SidebarReveal` or
/// `ToolbarReveal`).
#[derive(IntoElement)]
pub(crate) struct FloatingChrome {
    surface: Rect,
    island: Rect,
    flush: bool,
    show_shadows: bool,
    fill: BarFill,
    child: AnyElement,
}

impl FloatingChrome {
    pub(crate) fn new(
        surface: Rect,
        island: Rect,
        flush: bool,
        show_shadows: bool,
        fill: BarFill,
        child: impl IntoElement,
    ) -> Self {
        Self {
            surface,
            island,
            flush,
            show_shadows,
            fill,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for FloatingChrome {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let dark = matches!(theme.appearance, Appearance::Dark);
        let floor = match self.fill {
            BarFill::Floor(color) => Some(color),
            BarFill::Clear => None,
        };
        let border_color = if high_contrast {
            theme.palette.text
        } else if dark {
            COMPACT.border
        } else {
            COMPACT.light_border
        };
        let radius = bar_radius(self.flush, theme);
        let border_width = if self.flush {
            px(0.0)
        } else {
            COMPACT.border_width
        };

        let bar = bar_in_island(self.surface, self.island);
        let shadows = self.show_shadows && !high_contrast;
        // A material would show the inside of a plain shadow.
        let hollow_shadow = (shadows && floor.is_none()).then(|| PopupShadowSpec {
            depth: PopupShadowDepth::Reveal,
            corner_radius_dip: radius.into(),
            appearance: theme.appearance,
            scale_factor: window.scale_factor(),
        });
        let shadow = (shadows && floor.is_some()).then(|| {
            let color = if dark {
                COMPACT.shadow_dark
            } else {
                COMPACT.shadow_light
            };
            vec![BoxShadow {
                color: color.into(),
                offset: point(px(0.0), COMPACT.shadow_offset),
                // GPUI's blur radius is the Gaussian sigma; a composition
                // `DropShadow` blurs with sigma = radius / 3 (as in
                // `popup_shadow.rs`), which keeps it inside `SHADOW_PADDING`.
                blur_radius: COMPACT.shadow_blur / 3.0,
                spread_radius: px(0.0),
                inset: false,
            }]
        });

        let hollow_shadow = hollow_shadow.and_then(|spec| {
            let view = window.current_view();
            let grid = PopupShadowCache::get_or_request(spec, cx, move |cx| cx.notify(view))?;
            Some(
                div()
                    .absolute()
                    .left(px(bar.x) - grid.insets.left_dip())
                    .top(px(bar.y) - grid.insets.top_dip())
                    .w(px(bar.width) + grid.insets.horizontal_dip())
                    .h(px(bar.height) + grid.insets.vertical_dip())
                    .child(grid.render_layer()),
            )
        });

        div().relative().size_full().children(hollow_shadow).child(
            div()
                .absolute()
                .left(px(bar.x))
                .top(px(bar.y))
                .w(px(bar.width))
                .h(px(bar.height))
                .overflow_hidden()
                .when_some(floor, Styled::bg)
                .rounded(radius)
                .when(border_width > px(0.0), |el| {
                    el.border(border_width).border_color(border_color)
                })
                .when_some(shadow, Styled::shadow)
                .child(self.child),
        )
    }
}

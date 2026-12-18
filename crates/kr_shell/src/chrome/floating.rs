//! Rounded clipped overlay wrapper for compact floating chrome
//! (ported from `floating_chrome.cpp:41-239`).
//!
//! Renders an opaque theme-coloured floor beneath the surface (`FloorColor`,
//! `floating_chrome.cpp:41-50`), clips to `compact.radius` (`6` DIP, resolved
//! through `CornerStyle`, unless `flush`), draws `compact.border_width` (`1` DIP)
//! border (`compact.border` dark / `compact.light_border` light), and applies
//! KryptonUI's compact drop shadow (`shadow_blur = 16` DIP composition radius,
//! `shadow_offset = 3` DIP) when `show_shadows && !high_contrast`.

use gpui::prelude::*;
use gpui::{AnyElement, App, BoxShadow, IntoElement, RenderOnce, Rgba, Window, div, point, px};
use kr_core::core::geometry::Rect;
use kr_ui::{ActiveTheme as _, Appearance, tokens::chrome::COMPACT};

/// Floating chrome wrapper around a compact reveal surface (`SidebarReveal` or
/// `ToolbarReveal`).
#[derive(IntoElement)]
pub(crate) struct FloatingChrome {
    surface: Rect,
    island: Rect,
    flush: bool,
    show_shadows: bool,
    child: AnyElement,
}

impl FloatingChrome {
    pub(crate) fn new(
        surface: Rect,
        island: Rect,
        flush: bool,
        show_shadows: bool,
        child: impl IntoElement,
    ) -> Self {
        Self {
            surface,
            island,
            flush,
            show_shadows,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for FloatingChrome {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let dark = matches!(theme.appearance, Appearance::Dark);

        // Opaque theme floor (`FloatingChrome::FloorColor`, `floating_chrome.cpp:41-50`).
        let floor = Rgba {
            a: 1.0,
            ..theme.palette.overlay
        };
        let border_color = if high_contrast {
            theme.palette.text
        } else if dark {
            COMPACT.border
        } else {
            COMPACT.light_border
        };
        let radius = if self.flush {
            px(0.0)
        } else {
            theme.resolve_radius(COMPACT.radius)
        };
        let border_width = if self.flush {
            px(0.0)
        } else {
            COMPACT.border_width
        };

        let left = (self.surface.x - self.island.x).max(0.0);
        let top = (self.surface.y - self.island.y).max(0.0);
        let right = (self.island.right() - self.surface.right()).max(0.0);
        let bottom = (self.island.bottom() - self.surface.bottom()).max(0.0);

        let shadow = (self.show_shadows && !high_contrast).then(|| {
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

        div()
            .size_full()
            .pl(px(left))
            .pt(px(top))
            .pr(px(right))
            .pb(px(bottom))
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .bg(floor)
                    .rounded(radius)
                    .when(border_width > px(0.0), |el| {
                        el.border(border_width).border_color(border_color)
                    })
                    .when_some(shadow, Styled::shadow)
                    .child(self.child),
            )
    }
}

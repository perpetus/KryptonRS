//! Progress feedback during the workspace creation edge gesture.

use gpui::prelude::*;
use gpui::{AnyElement, PathBuilder, canvas, div, point, px, rgb, svg};
use kr_core::metrics::workspace_swipe::{ADD_ENTRY_PROGRESS, ADD_ENTRY_TRAVEL};
use kr_ui::{Icon, IconRole, IconView, Theme, color::mix, tokens::workspace::swipe_add as token};

pub(super) fn badge(progress: f32, theme: &Theme) -> AnyElement {
    let entry = (progress / ADD_ENTRY_PROGRESS).clamp(0.0, 1.0);
    let portion = (1.0 - (std::f32::consts::PI * progress.clamp(0.0, 1.0)).cos()) / 2.0;
    let text = theme.chrome_ink.text;
    let high_contrast = theme.system.high_contrast;
    let accent = theme.accent;
    let ready = progress >= 1.0;
    let stroke = if ready {
        token::READY_STROKE
    } else {
        token::STROKE
    };
    let badge_fill = if high_contrast {
        theme.palette.pill
    } else {
        mix(accent, rgb(token::MIX_WHITE), 0.15)
    };
    let arc = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if portion <= 0.0 {
                return;
            }
            let radius = (bounds.size.width - stroke) / 2.0;
            let center = bounds.center();
            let endpoint = |fraction: f32| {
                let angle = std::f32::consts::TAU * fraction;
                point(
                    center.x - radius * angle.sin(),
                    center.y - radius * angle.cos(),
                )
            };
            let radii = point(radius, radius);
            let mut path = PathBuilder::stroke(stroke);
            path.move_to(endpoint(0.0));
            let first = portion.min(0.5);
            path.arc_to(radii, px(0.0), false, false, endpoint(first));
            if portion > first {
                path.arc_to(radii, px(0.0), false, false, endpoint(portion));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, text);
            }
        },
    )
    .absolute()
    .inset_0();
    div()
        .absolute()
        .inset_0()
        .when(!high_contrast, |root| {
            root.child(
                svg()
                    .absolute()
                    .right(px(0.0))
                    .top_0()
                    .h_full()
                    .w(token::GRADIENT * entry)
                    .opacity(entry)
                    .path("icons/workspace-add-glow.svg")
                    .text_color(accent),
            )
        })
        .child(
            div()
                .absolute()
                .top(gpui::relative(0.5))
                .mt(-token::BADGE / 2.0)
                .right(token::INSET - px((1.0 - entry) * ADD_ENTRY_TRAVEL * token::CONTAINER))
                .size(token::BADGE)
                .rounded_full()
                .bg(badge_fill)
                .flex()
                .items_center()
                .justify_center()
                .child(arc)
                .child(
                    IconView::new(Icon::Role(IconRole::Add))
                        .size(token::BADGE * token::ICON_FRACTION)
                        .color(if ready && !high_contrast {
                            accent
                        } else {
                            text
                        }),
                ),
        )
        .into_any_element()
}

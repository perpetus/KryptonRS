//! The way back for a pinned tab that has left the page it was pinned on: the
//! tab's icon becomes a button, and a slash separates it from the title.

use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, MouseButton, PathBuilder, Pixels, Point, Rgba, Role,
    Window, canvas, div, point, px,
};
use kr_core::core::ids::TabId;
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, HoverFill};

const FADE: Duration = Duration::from_millis(100);
/// How far the title moves up to make room for the hint.
const TITLE_LIFT: f32 = 6.0;
const HINT_OPACITY: f32 = 0.6;
const HINT_SIZE: Pixels = px(10.0);
const HINT_LINE: Pixels = px(12.0);
/// The gap between the row's edge and the button.
const INSET: Pixels = px(2.0);
/// The button's room after the icon.
pub(super) const TRAILING: Pixels = px(4.0);
const SLASH_WIDTH: Pixels = px(2.5);
const SLASH_HEIGHT: f32 = 16.0;
const SLASH_ANGLE: f32 = 15.0;
const SLASH_ALPHA: f32 = 0.3;

/// Whether the pointer is on a row's reset button, and since when.
#[derive(Default)]
pub(super) struct ResetHover {
    hovered: bool,
    changed: Option<Instant>,
}

impl ResetHover {
    /// How much of the hint shows, from 0 to 1. Asks for the next frame while
    /// it moves.
    pub(super) fn progress(hover: &Entity<Self>, window: &Window, cx: &App) -> f32 {
        let state = hover.read(cx);
        let target = if state.hovered { 1.0 } else { 0.0 };
        let Some(elapsed) = state.changed.map(|changed| changed.elapsed()) else {
            return target;
        };
        if elapsed >= FADE || !cx.theme().animations_enabled(cx) {
            return target;
        }
        window.request_animation_frame();
        let moved = gpui::ease_in_out(elapsed.as_secs_f32() / FADE.as_secs_f32());
        if state.hovered { moved } else { 1.0 - moved }
    }
}

/// Where the row's title sits at `progress`.
pub(super) fn title_offset(progress: f32) -> Pixels {
    px(-TITLE_LIFT * progress)
}

/// The hint under the lifted title.
pub(super) fn hint(progress: f32) -> Option<AnyElement> {
    (progress > 0.0).then(|| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(TITLE_LIFT * progress))
            .truncate()
            .text_size(HINT_SIZE)
            .line_height(HINT_LINE)
            .opacity(HINT_OPACITY * progress)
            .child(t!("tabs-reset-pinned-tab"))
            .into_any_element()
    })
}

/// The button behind the row's icon, whose left edge is at `icon`.
pub(super) fn button(
    tab: TabId,
    icon: Pixels,
    row_height: Pixels,
    ink: Rgba,
    hover: Entity<ResetHover>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let left = (icon - theme.spacing.tab_padding).max(px(0.0)) + INSET;
    let width = icon + theme.spacing.icon_size + TRAILING - left;
    let radius = theme.resolve_radius(theme.radii.tab);
    let hovered = hover.read(cx).hovered;
    div()
        .id(("tab-reset", tab.get()))
        .role(Role::Button)
        .aria_label(t!("tabs-reset-pinned-tab"))
        .absolute()
        .left(left)
        .top(INSET)
        .w(width)
        .h(row_height - INSET * 2.0)
        .rounded_l(radius)
        .child(
            HoverFill::button(faded(ink, 0.1), radius)
                .pressed(faded(ink, 0.2))
                .square_right(),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_hover(move |hovered, _, cx| {
            hover.update(cx, |state, cx| {
                state.hovered = *hovered;
                state.changed = Some(Instant::now());
                cx.notify();
            });
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .when(!hovered, |button| {
            button.child(slash(ink).absolute().right_0().top_0().h_full())
        })
        .into_any_element()
}

/// The horizontal strip's button: only the slash, between icon and title.
pub(crate) fn strip_button(
    tab: TabId,
    ink: Rgba,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    div()
        .id(("tab-reset", tab.get()))
        .role(Role::Button)
        .aria_label(t!("tabs-reset-pinned-tab"))
        .relative()
        .flex_none()
        .size(theme.spacing.icon_size)
        .flex()
        .justify_center()
        .rounded(radius)
        .child(HoverFill::button(faded(ink, 0.1), radius).pressed(faded(ink, 0.2)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(slash(ink).h_full())
        .into_any_element()
}

fn faded(ink: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: ink.a * alpha,
        ..ink
    }
}

fn slash(ink: Rgba) -> gpui::Div {
    let (sin, cos) = SLASH_ANGLE.to_radians().sin_cos();
    let half: Point<Pixels> = point(px(sin * SLASH_HEIGHT / 2.0), px(-cos * SLASH_HEIGHT / 2.0));
    div().w(SLASH_WIDTH).child(
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let mut path = PathBuilder::stroke(SLASH_WIDTH);
                path.move_to(bounds.center() + half);
                path.line_to(bounds.center() - half);
                if let Ok(path) = path.build() {
                    window.paint_path(path, faded(ink, SLASH_ALPHA));
                }
            },
        )
        .size_full(),
    )
}

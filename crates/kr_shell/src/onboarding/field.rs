//! The page as a colour field: dots, the theme's points, and dragging them
//! (`OnboardingView::BuildField` and `RenderField`).

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Role, Window, canvas, div, px, svg,
};
use kr_core::{
    core::geometry::{Point, Rect},
    metrics::theme_editor as metrics,
    model::{
        ui_text::onboarding::OnboardingText,
        workspace_theme::{MAX_THEME_POINTS, WorkspaceTheme, clamp_theme_point},
    },
    presentation::onboarding::{Onboarding, geometry::color_field_position},
};
use kr_ui::{ActiveTheme as _, FocusRing, tokens::motion::curves};

use crate::chrome::{backdrop::core_color_to_rgba, editor_palette::editor_colors};

use super::{
    OnboardingView,
    controls::Control,
    motion::{Clock, Spring},
    ui::{Ui, words},
};

const DOTS: &str = "icons/workspace-theme-dots.svg";
/// The dot artwork's side. Its pattern repeats across tiles.
const DOTS_EXTENT: f32 = 360.0;

pub(super) struct Field {
    /// Where each point is drawn, from the client origin.
    points: [Option<(Spring, Spring)>; MAX_THEME_POINTS],
    dragging: bool,
    /// The newest drag position still waiting for its frame.
    pending: Option<Point>,
    frame_pending: bool,
}

impl Field {
    pub(super) const fn new() -> Self {
        Self {
            points: [None; MAX_THEME_POINTS],
            dragging: false,
            pending: None,
            frame_pending: false,
        }
    }

    /// Presets, keys and harmonies spring to their place; a drag follows the
    /// pointer.
    pub(super) fn follow(&mut self, theme: Option<&WorkspaceTheme>, field: Rect, clock: Clock) {
        let count = theme.map_or(0, |theme| theme.point_count);
        let positions = theme.into_iter().flat_map(|theme| theme.points.iter());
        let mut positions = positions.take(count);
        let jump = Clock {
            animate: clock.animate && !self.dragging,
            ..clock
        };
        for point in &mut self.points {
            let Some(target) = positions.next() else {
                *point = None;
                continue;
            };
            let at = color_field_position(field, target.position);
            match point {
                Some((x, y)) => {
                    x.retarget(at.x, curves::ONBOARDING_POINT_SPRING, jump);
                    y.retarget(at.y, curves::ONBOARDING_POINT_SPRING, jump);
                }
                None => {
                    *point = Some((Spring::rest(at.x, clock.now), Spring::rest(at.y, clock.now)));
                }
            }
        }
    }

    /// Forgets the points and any drag once the page stops being the field.
    pub(super) fn reset(&mut self) {
        *self = Self {
            frame_pending: self.frame_pending,
            ..Self::new()
        };
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.points
            .iter()
            .flatten()
            .any(|(x, y)| x.moving(now, 0.1) || y.moving(now, 0.1))
    }

    /// The field over the whole page `area`.
    pub(super) fn element(
        &self,
        ui: &mut Ui<'_, '_>,
        vm: &Onboarding<'_>,
        area: Rect,
    ) -> AnyElement {
        let drawn = ui.draw(Control::Field);
        let ring = ui.ringed(&drawn);
        let colors = editor_colors(ui.cx.theme());
        let theme = vm.color.theme;
        let now = ui.clock.now;
        let handles = self.points.iter().enumerate().filter_map(|(index, point)| {
            let (x, y) = (*point)?;
            let fill = theme?.points.get(index)?.color;
            let (size, border) = if index == 0 {
                (metrics::PRIMARY_SIZE, metrics::PRIMARY_BORDER)
            } else {
                (metrics::SECONDARY_SIZE, metrics::SECONDARY_BORDER)
            };
            let outer = 2.0f32.mul_add(border, size);
            Some(
                div()
                    .absolute()
                    .left(px(x.value(now) - area.x - outer / 2.0))
                    .top(px(y.value(now) - area.y - outer / 2.0))
                    .size(px(outer))
                    .rounded_full()
                    .border(px(border))
                    .border_color(colors.point_border)
                    .bg(core_color_to_rgba(fill)),
            )
        });
        let position = vm
            .color
            .theme
            .filter(|theme| theme.point_count > 0)
            .map_or(Point { x: 0.5, y: 0.5 }, |theme| theme.points[0].position);
        let field = vm.color.field;
        div()
            .id(Control::Field.id())
            .role(Role::Slider)
            .aria_label(words(OnboardingText::OnboardingColorField))
            .track_focus(&drawn.focus)
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                ui.cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.begin_paint(event.position, window, cx);
                }),
            )
            .on_key_down(ui.cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let mut to = position;
                match event.keystroke.key.as_str() {
                    "left" => to.x -= metrics::KEYBOARD_STEP,
                    "right" => to.x += metrics::KEYBOARD_STEP,
                    "up" => to.y -= metrics::KEYBOARD_STEP,
                    "down" => to.y += metrics::KEYBOARD_STEP,
                    "home" => to = Point { x: 0.5, y: 0.5 },
                    _ => return,
                }
                cx.stop_propagation();
                view.paint(color_field_position(field, clamp_theme_point(to)), cx);
            }))
            .child(dots(area, colors.dots))
            .children(handles)
            .when(self.dragging, |element| element.child(tracker(ui.cx)))
            .when(ring, |element| {
                element.child(FocusRing::new(px(0.0)).margin(px(0.0), px(0.0)))
            })
            .into_any_element()
    }
}

fn dots(area: Rect, color: gpui::Rgba) -> impl IntoElement {
    let count = |length: f32| {
        let tiles = (length / DOTS_EXTENT).ceil().max(0.0);
        // A display is never wide enough to come near the cast's limit.
        std::iter::successors(Some(0.0f32), |index| Some(index + 1.0))
            .take_while(move |index| *index < tiles)
    };
    let tiles = count(area.height).flat_map(move |row| {
        count(area.width).map(move |column| {
            svg()
                .path(DOTS)
                .absolute()
                .left(px(column * DOTS_EXTENT))
                .top(px(row * DOTS_EXTENT))
                .size(px(DOTS_EXTENT))
                .text_color(color)
        })
    });
    div().absolute().inset_0().overflow_hidden().children(tiles)
}

/// Follows a drag anywhere in the window, as pointer capture does.
fn tracker(cx: &Context<OnboardingView>) -> impl IntoElement {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let moves = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    drop(moves.update(cx, |view, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            view.drag_paint(event.position, window, cx);
                        } else {
                            // The release went to another window.
                            view.end_paint(cx);
                        }
                    }));
                }
            });
            let ups = view;
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    drop(ups.update(cx, OnboardingView::end_paint));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

impl OnboardingView {
    fn client_point(&self, position: gpui::Point<Pixels>, cx: &Context<Self>) -> Point {
        let client = self.session.read(cx).window_state().client;
        Point {
            x: client.x + f32::from(position.x),
            y: client.y + f32::from(position.y),
        }
    }

    fn begin_paint(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.field.dragging = true;
        cx.notify();
        self.drag_paint(position, window, cx);
    }

    /// Sends the newest position once per frame.
    fn drag_paint(&mut self, position: gpui::Point<Pixels>, window: &Window, cx: &Context<Self>) {
        self.field.pending = Some(self.client_point(position, cx));
        if self.field.frame_pending {
            return;
        }
        self.field.frame_pending = true;
        let view = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            drop(view.update(cx, |view, cx| {
                view.field.frame_pending = false;
                if let Some(point) = view.field.pending.take() {
                    view.paint(point, cx);
                }
            }));
        });
    }

    fn end_paint(&mut self, cx: &mut Context<Self>) {
        self.field.dragging = false;
        if let Some(point) = self.field.pending.take() {
            self.paint(point, cx);
        }
        cx.notify();
    }

    fn paint(&self, client: Point, cx: &mut Context<Self>) {
        self.answer(cx, move |session, cx| {
            session.paint_onboarding_color(client, cx);
        });
    }
}

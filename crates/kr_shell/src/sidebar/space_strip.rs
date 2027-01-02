//! The footer's Space icons. A click switches Spaces; dragging an icon past its
//! neighbours changes their order.
//!
//! The carried icon stays in the row and trades places with the icon the
//! pointer is over, while the others step back. The browser owns the order, so
//! the row keeps the dropped one only until the browser has answered.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, Entity, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Rgba, Role, ScrollDelta,
    ScrollEvent, ScrollHandle, SharedString, StyleRefinement, Subscription, Task, WeakEntity,
    Window, canvas, div, point, px,
};
use kr_core::{
    core::ids::SpaceId,
    model::{layout::LayoutFlag, menu::MenuKind, space::Space},
};
use kr_ui::{
    ActiveTheme as _, ChromeInk, FocusStop, HoverFill,
    tokens::{
        chrome::NARROW_RAIL_SPACE_GLYPH,
        motion::{SIDEBAR_DRAG_SHIFT_MS, curves},
        workspace::WORKSPACE_FOOTER,
    },
};

use crate::{
    Browser, DirtySignal, ShellSession, chrome::backdrop::core_color_to_rgba,
    workspace::popup::glyph_font_family,
};

/// Pointer travel in DIPs that turns a press into a drag.
const DRAG_START: f32 = 5.0;
/// Longest wait for the browser to publish a dropped order.
const DROP_WAIT: Duration = Duration::from_millis(600);

#[derive(Clone, Copy)]
struct SpaceDrag {
    space: SpaceId,
    /// Place the icon has moved to.
    to: usize,
    start_x: Pixels,
    moving: bool,
    /// Released, waiting for the browser's order.
    dropped: bool,
}

/// An icon on its way to the place it has just been given.
#[derive(Clone, Copy)]
struct Slide {
    space: SpaceId,
    from: f32,
    started: Instant,
}

pub(crate) struct SpaceStrip {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    scroll: ScrollHandle,
    /// Where the icons are in the window.
    row: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<SpaceDrag>,
    slides: Vec<Slide>,
    /// The Space whose icon was clicked, or that a drag went on to, until the
    /// browser shows it.
    clicked: Option<SpaceId>,
    /// The release that ended a drag is not a click on the icon under it.
    swallow_click: bool,
    escape: Option<Subscription>,
    drop_wait: Option<Task<()>>,
    _signal: Subscription,
}

impl SpaceStrip {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            browser,
            scroll: ScrollHandle::new(),
            row: Rc::default(),
            drag: None,
            slides: Vec::new(),
            clicked: None,
            swallow_click: false,
            escape: None,
            drop_wait: None,
            _signal: cx.observe(signal, |this, _, cx| {
                this.follow_browser(cx);
                cx.notify();
            }),
        }
    }

    /// The strip in the room the footer's buttons leave it. It has a view of
    /// its own size, so a sliding icon redraws the strip and not the sidebar.
    pub(super) fn placed(strip: Entity<Self>) -> impl IntoElement {
        strip.cached(StyleRefinement::default().flex_1().min_w_0().h_full())
    }

    /// Whether an icon is being carried.
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some_and(|drag| drag.moving && !drag.dropped)
    }

    /// Puts a carried icon back.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.filter(|drag| !drag.dropped) else {
            return;
        };
        if let Some(home) = self.place_of(drag.space, cx) {
            self.carry_to(home, cx);
        }
        self.swallow_click = drag.moving;
        self.end();
        cx.notify();
    }

    fn end(&mut self) {
        self.drag = None;
        self.escape = None;
        self.drop_wait = None;
    }

    fn slot() -> f32 {
        f32::from(WORKSPACE_FOOTER.button_size + WORKSPACE_FOOTER.gap)
    }

    /// The browser's order.
    fn spaces(&self, cx: &App) -> Vec<SpaceId> {
        self.session.upgrade().map_or_else(Vec::new, |session| {
            let store = session.read(cx).store();
            let spaces = store.workspaces().spaces();
            spaces.iter().filter_map(|space| space.id).collect()
        })
    }

    fn place_of(&self, space: SpaceId, cx: &App) -> Option<usize> {
        self.spaces(cx).iter().position(|id| *id == space)
    }

    /// Lets go of a drag once the browser's order has it, or has no such Space.
    fn follow_browser(&mut self, cx: &Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        let place = self.place_of(drag.space, cx);
        if place.is_none() || (drag.dropped && place == Some(drag.to)) {
            self.end();
        }
    }

    fn press(&mut self, space: SpaceId, event: &MouseDownEvent, cx: &Context<Self>) {
        self.swallow_click = false;
        let modifiers = event.modifiers;
        if modifiers.control || modifiers.shift || modifiers.alt {
            return;
        }
        let spaces = self.spaces(cx);
        let Some(to) = spaces.iter().position(|id| *id == space) else {
            return;
        };
        if spaces.len() < 2 || !self.browser.library_capabilities().move_spaces {
            return;
        }
        self.end();
        self.drag = Some(SpaceDrag {
            space,
            to,
            start_x: event.position.x,
            moving: false,
            dropped: false,
        });
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut().filter(|drag| !drag.dropped) else {
            return;
        };
        if !event.dragging() {
            // Released somewhere this window didn't hear of.
            self.cancel(cx);
            return;
        }
        if !drag.moving {
            if f32::from(event.position.x - drag.start_x).abs() <= DRAG_START {
                return;
            }
            drag.moving = true;
            let strip = cx.weak_entity();
            self.escape = Some(cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    let _closed = strip.update(cx, Self::cancel);
                }
            }));
            cx.notify();
        }
        let count = self.spaces(cx).len();
        if let Some(to) = self.place_under(event.position.x, count) {
            self.carry_to(to, cx);
        }
    }

    /// The place the carried icon takes for a pointer at `x`: beside the icon
    /// there, on the side of it the pointer is nearer to.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "clamped to the number of Spaces"
    )]
    fn place_under(&self, x: Pixels, count: usize) -> Option<usize> {
        let at = self.drag?.to;
        let last = count.checked_sub(1)?;
        let across = f32::from(x - self.row.get().left()) / Self::slot();
        let over = across.floor().clamp(0.0, last as f32) as usize;
        let icon = f32::from(WORKSPACE_FOOTER.button_size) / Self::slot();
        let first_half = across - (over as f32) < icon / 2.0;
        Some(match over.cmp(&at) {
            std::cmp::Ordering::Equal => at,
            std::cmp::Ordering::Greater => over - usize::from(first_half),
            std::cmp::Ordering::Less => over + usize::from(!first_half),
        })
    }

    /// Moves the carried icon to `to`; every icon that changes place slides.
    #[expect(clippy::cast_precision_loss, reason = "places are far below the limit")]
    fn carry_to(&mut self, to: usize, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.filter(|drag| drag.to != to) else {
            return;
        };
        let now = Instant::now();
        let before = self.shown(&self.spaces(cx));
        if let Some(drag) = self.drag.as_mut() {
            drag.to = to;
        }
        let after = self.shown(&self.spaces(cx));
        if cx.theme().animations_enabled(cx) {
            let slides = after
                .iter()
                .enumerate()
                .filter_map(|(place, &space)| {
                    let was = before.iter().position(|id| *id == space)?;
                    let from =
                        (was as f32 - place as f32) * Self::slot() + self.offset(space, now, cx).0;
                    (from != 0.0).then_some(Slide {
                        space,
                        from,
                        started: now,
                    })
                })
                .collect();
            self.slides = slides;
        } else {
            self.slides.clear();
        }
        debug_assert!(after.contains(&drag.space));
        cx.notify();
    }

    /// `spaces` with the carried icon in its current place.
    fn shown(&self, spaces: &[SpaceId]) -> Vec<SpaceId> {
        let mut shown = spaces.to_vec();
        if let Some(drag) = self.drag
            && let Some(from) = shown.iter().position(|id| *id == drag.space)
        {
            let space = shown.remove(from);
            shown.insert(drag.to.min(shown.len()), space);
        }
        shown
    }

    /// How far an icon still is from its place, and whether it is moving.
    fn offset(&self, space: SpaceId, now: Instant, cx: &App) -> (f32, bool) {
        let Some(slide) = self.slides.iter().find(|slide| slide.space == space) else {
            return (0.0, false);
        };
        let duration = cx.theme().duration(SIDEBAR_DRAG_SHIFT_MS);
        let elapsed = now.saturating_duration_since(slide.started);
        if elapsed >= duration {
            return (0.0, false);
        }
        let progress = elapsed.as_secs_f32() / duration.as_secs_f32();
        let eased = curves::TAB_DRAG_SHIFT.evaluate(progress);
        (slide.from * (1.0 - eased), true)
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.filter(|drag| !drag.dropped) else {
            return;
        };
        self.swallow_click = drag.moving;
        if !drag.moving || self.place_of(drag.space, cx) == Some(drag.to) {
            self.end();
            cx.notify();
            return;
        }
        self.escape = None;
        if let Some(drag) = self.drag.as_mut() {
            drag.dropped = true;
        }
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                session.move_space(drag.space, drag.to, cx);
            });
        });
        // The browser may refuse, and then says nothing.
        self.drop_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROP_WAIT).await;
            let _closed = this.update(cx, |this, cx| {
                this.end();
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Lets the list slide to `space`, as after a click on its icon.
    pub(super) const fn slide_to(&mut self, space: SpaceId) {
        self.clicked = Some(space);
    }

    /// The Space a click asked for, once.
    pub(super) const fn take_clicked(&mut self) -> Option<SpaceId> {
        self.clicked.take()
    }

    fn select(&mut self, space: SpaceId, event: &ClickEvent, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.swallow_click) {
            return;
        }
        // The keyboard switches at once.
        self.clicked = matches!(event, ClickEvent::Mouse(_)).then_some(space);
        crate::session::commands::request(
            &self.session,
            kr_core::command::UiCommand::Spaces(kr_core::command::spaces::SpaceAction::Select(
                space,
            )),
            crate::session::commands::click_origin(event.modifiers()),
            cx,
        );
    }

    fn open_menu(&self, space: SpaceId, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(session) = self.session.upgrade() else {
            return;
        };
        session.update(cx, |session, cx| {
            let anchor = session.surface_point_to_frame(true, event.position);
            let full = event.modifiers.shift;
            let _request = session.request_menu(MenuKind::Space, space.get(), anchor, full, cx);
        });
    }

    fn icon(
        &self,
        id: SpaceId,
        space: &Space,
        active: bool,
        offset: f32,
        ink: ChromeInk,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let glyph = if space.glyph.is_empty() {
            NARROW_RAIL_SPACE_GLYPH
        } else {
            space.glyph.as_str()
        };
        let tint = if !high_contrast && space.color.a() > 0 {
            core_color_to_rgba(space.color)
        } else {
            ink.icon
        };
        let carried = self
            .drag
            .is_some_and(|drag| drag.space == id && drag.moving && !drag.dropped);
        let opacity = if self.dragging() && !carried {
            WORKSPACE_FOOTER.reorder_opacity
        } else if active || carried || high_contrast {
            1.0
        } else {
            WORKSPACE_FOOTER.inactive_opacity
        };
        let hover = theme.palette.tab_hover;
        let radius = theme.resolve_radius(theme.radii.button);
        let button = div()
            .id(("space-switch", id.get()))
            .role(Role::Button)
            .aria_label(SharedString::from(space.name.clone()))
            .aria_selected(active)
            .relative()
            .left(px(offset))
            .flex_none()
            .size(WORKSPACE_FOOTER.button_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(
                HoverFill::button(hover, radius)
                    .base(if carried {
                        hover
                    } else if active && high_contrast {
                        theme.palette.tab_active
                    } else {
                        Rgba::default()
                    })
                    .enabled(!self.dragging()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, _, cx| this.press(id, event, cx)),
            )
            .on_click(cx.listener(move |this, event, _, cx| this.select(id, event, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event, _, cx| this.open_menu(id, event, cx)),
            )
            .child(
                div()
                    .font_family(glyph_font_family(glyph, theme))
                    .text_size(WORKSPACE_FOOTER.icon_size)
                    .text_color(tint)
                    .opacity(opacity)
                    .child(SharedString::from(glyph.to_owned())),
            );
        // The row clips, so the rectangle stays inside.
        FocusStop::new(button, radius).inset().into_any_element()
    }

    /// Measures the row and follows the pointer while an icon is pressed.
    fn probe(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let row = Rc::clone(&self.row);
        let moved = cx.weak_entity();
        let released = moved.clone();
        let pressed = |strip: &WeakEntity<Self>, cx: &App| {
            strip
                .upgrade()
                .is_some_and(|strip| strip.read(cx).drag.is_some())
        };
        canvas(
            move |bounds, window, _| row.set(window.visual_bounds(bounds)),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && pressed(&moved, cx) {
                        let _closed = moved.update(cx, |strip, cx| strip.pointer_moved(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && pressed(&released, cx)
                    {
                        let _closed = released.update(cx, Self::released);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Scrolls the row sideways, by the wheel as well.
fn scroll_row(scroll: &ScrollHandle, event: &ScrollEvent, cx: &mut App) {
    let (dx, dy) = match event.delta {
        ScrollDelta::Pixels(by) => (f32::from(by.x), f32::from(by.y)),
        ScrollDelta::Lines(by) => (by.x * 28.0, by.y * 28.0),
        ScrollDelta::Pages(by) => {
            let view = scroll.bounds().size;
            (by.x * f32::from(view.width), by.y * f32::from(view.height))
        }
    };
    let delta = if dx.abs() > 0.01 { dx } else { dy };
    if delta.abs() < 0.01 {
        return;
    }
    let current = scroll.offset();
    let end = f32::from(scroll.max_offset().x).max(0.0);
    let next = (f32::from(current.x) + delta).clamp(-end, 0.0);
    if (next - f32::from(current.x)).abs() > 0.01 {
        scroll.set_offset(point(px(next), current.y));
        cx.stop_propagation();
    }
}

impl Render for SpaceStrip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let mut icons = Vec::new();
        let mut moving = false;
        let mut swipes = false;
        if let Some(session) = self.session.upgrade() {
            let session = session.read(cx);
            let ink = session.control_ink(cx).0;
            let workspaces = session.store().workspaces();
            swipes = session.layout_prefs().flags.has(LayoutFlag::WorkspaceSwipe);
            for id in self.shown(&self.spaces(cx)) {
                if let Some(space) = workspaces.find(id) {
                    let (offset, slides) = self.offset(id, now, cx);
                    moving |= slides;
                    let active = workspaces.active() == Some(id);
                    icons.push(self.icon(id, space, active, offset, ink, cx));
                }
            }
        }
        if moving {
            window.request_animation_frame();
        } else {
            self.slides.clear();
        }
        let scroll = self.scroll.clone();
        div()
            .id("sidebar-workspace-footer-scroll")
            .size_full()
            .flex()
            .items_center()
            // The row scrolls sideways when swipes don't switch Spaces
            // (`sidebar_chrome.cpp:191-194, 322-323`).
            .when(!swipes, |el| {
                el.overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(move |event, _, cx| scroll_row(&scroll, event, cx))
            })
            .when(swipes, Styled::overflow_hidden)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .mx_auto()
                    .flex()
                    .items_center()
                    .gap(WORKSPACE_FOOTER.gap)
                    .child(self.probe(cx))
                    .children(icons),
            )
    }
}

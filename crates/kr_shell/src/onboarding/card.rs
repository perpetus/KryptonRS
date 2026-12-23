//! The card that asks each question, and the opening screen that stands where
//! it will (`BuildCard`, `BuildIgnition` and `Place` in `onboarding_view.cpp`).

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Div, Pixels, Role, ScrollHandle,
    SharedString, Size, Window, canvas, div, point, px, size,
};
use kr_core::{
    core::geometry::Rect,
    layout::shell_layout::ShellLayout,
    model::{
        layout::LayoutPrefs,
        onboarding::{ImportPhase, OnboardingStep},
        ui_text::onboarding::OnboardingText,
    },
    presentation::onboarding::{
        Onboarding,
        geometry::place_onboarding_card,
        steps::{OnboardingRail, onboarding_copy},
    },
};
use kr_ui::{
    ActiveTheme as _, ProgressRing,
    tokens::{motion::curves, settings::ONBOARDING},
};

use super::{
    Expanded, OnboardingView,
    controls::{Control, probe},
    motion::{Clock, Spring},
    part::Pose,
    stage::{FirstScreen, Panel, Stage},
    steps,
    style::{GAP, HALF_GAP, rem},
    title::{Title, TitleStyle},
    ui::{ButtonSpec, Ui, words},
};

const BLOCK: Pixels = rem(ONBOARDING.card_padding_block_rem);
const INLINE: Pixels = rem(ONBOARDING.card_padding_inline_rem);
/// WinUI's `ProgressRing` stroke at this size.
const RING_STROKE: Pixels = px(2.0);

/// Where the card is and how far its body is scrolled.
pub(super) struct Card {
    place: Option<(Spring, Spring)>,
    /// Where the current screen is going, in client DIPs.
    pub rect: Rect,
    scroll: ScrollHandle,
    /// The rail's indicator, from its first dot.
    rail: Option<Spring>,
}

/// The widths a screen can take in a client area.
#[derive(Clone, Copy)]
pub(super) struct Widths {
    card: f32,
    first: f32,
    height: f32,
}

impl Widths {
    pub(super) fn new(client: Rect) -> Self {
        let margin = 2.0 * f32::from(rem(ONBOARDING.card_margin_rem));
        let room = (client.width - margin).max(0.0);
        let card = 2.0f32
            .mul_add(
                f32::from(INLINE),
                f32::from(rem(ONBOARDING.card_max_width_rem)),
            )
            .min(room);
        Self {
            card,
            first: (client.width * ONBOARDING.ignition_max_width).clamp(card, card.max(room)),
            height: (client.height - margin).max(0.0),
        }
    }

    /// The card's width between its paddings.
    pub(super) fn inner(self) -> Pixels {
        (px(self.card) - INLINE * 2.0).max(Pixels::ZERO)
    }
}

impl Card {
    pub(super) fn new() -> Self {
        Self {
            place: None,
            rect: Rect::default(),
            scroll: ScrollHandle::new(),
            rail: None,
        }
    }

    /// A hidden card is placed anew the next time it shows.
    pub(super) const fn hide(&mut self) {
        self.place = None;
    }

    pub(super) fn turn(&self) {
        self.scroll.set_offset(point(Pixels::ZERO, Pixels::ZERO));
    }

    pub(super) fn follow_rail(&mut self, rail: &OnboardingRail, clock: Clock) {
        let Some(selected) = rail.selected else {
            self.rail = None;
            return;
        };
        let step = f32::from(ONBOARDING.rail_dot + ONBOARDING.rail_gap);
        let over = f32::from(ONBOARDING.rail_active_width - ONBOARDING.rail_dot) / 2.0;
        let x = (selected as f32).mul_add(step, -over);
        match &mut self.rail {
            Some(spring) => spring.retarget(x, curves::ONBOARDING_POINT_SPRING, clock),
            None => self.rail = Some(Spring::rest(x, clock.now)),
        }
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.rail.is_some_and(|rail| rail.moving(now, 0.1)) || self.placing(now)
    }

    fn placing(&self, now: Instant) -> bool {
        self.place
            .is_some_and(|(x, y)| x.moving(now, 0.1) || y.moving(now, 0.1))
    }

    /// Scrolls a control the keyboard reached into view.
    pub(super) fn reveal(&self, control: Bounds<Pixels>) {
        let view = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        if control.bottom() + HALF_GAP > view.bottom() {
            offset.y -= control.bottom() + HALF_GAP - view.bottom();
        }
        if control.top() - HALF_GAP < view.top() {
            offset.y += view.top() - (control.top() - HALF_GAP);
        }
        self.scroll.set_offset(offset);
    }
}

/// Which screen a layer holds, and what places it.
#[derive(Clone, Copy)]
pub(super) struct Layer {
    /// The step the screen belongs to.
    pub step: OnboardingStep,
    pub current: bool,
    pub client: Rect,
    pub layout: ShellLayout,
    pub clock: Clock,
}

impl OnboardingView {
    /// Settles a measured screen, and says where to draw it this frame.
    fn place(
        &mut self,
        layer: &Layer,
        measured: Size<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Point<Pixels> {
        let rect = place_onboarding_card(
            layer.client,
            &layer.layout,
            layer.step,
            measured.width.into(),
            measured.height.into(),
        );
        let (x, y) = (rect.x - layer.client.x, rect.y - layer.client.y);
        if layer.current && self.card.rect != rect {
            self.card.rect = rect;
            let session = self.session.downgrade();
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| session.set_onboarding_card(rect, cx)));
            });
        }
        // The opening screen only ever stands in the middle.
        if layer.step == OnboardingStep::Ignition {
            return point(px(x), px(y));
        }
        let now = layer.clock.now;
        let (left, top) = self
            .card
            .place
            .get_or_insert_with(|| (Spring::rest(x, now), Spring::rest(y, now)));
        left.retarget(x, curves::ONBOARDING_MORPH_SPRING, layer.clock);
        top.retarget(y, curves::ONBOARDING_MORPH_SPRING, layer.clock);
        let at = point(px(left.value(now)), px(top.value(now)));
        if self.card.placing(now) {
            let view = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                drop(view.update(cx, |_, cx| cx.notify()));
            });
        }
        at
    }
}

/// Lays a screen out at its own height, then draws it where `place` puts it.
pub(super) fn floating(
    mut content: AnyElement,
    layer: &Layer,
    cx: &Context<OnboardingView>,
) -> impl IntoElement + use<> {
    let layer = *layer;
    let view = cx.weak_entity();
    canvas(
        move |bounds, window: &mut Window, cx: &mut App| {
            let measured = content.layout_as_root(
                size(
                    AvailableSpace::Definite(bounds.size.width),
                    AvailableSpace::MaxContent,
                ),
                window,
                cx,
            );
            let at = view
                .update(cx, |view, cx| view.place(&layer, measured, window, cx))
                .unwrap_or_default();
            let scale = window.scale_factor();
            // Text stays sharp only on whole device pixels.
            let snap = |value: Pixels| px((f32::from(value) * scale).round() / scale);
            content.prepaint_at(bounds.origin + point(snap(at.x), snap(at.y)), window, cx);
            content
        },
        |_, mut content, window, cx| content.paint(window, cx),
    )
    .absolute()
    .inset_0()
}

fn title_style(ui: &Ui<'_, '_>, opening: bool) -> TitleStyle {
    let (size, line_height, tracking) = if opening {
        (
            ONBOARDING.ignition_title_rem,
            ONBOARDING.ignition_line_height,
            ONBOARDING.ignition_tracking,
        )
    } else {
        (
            ONBOARDING.title_rem,
            ONBOARDING.title_line_height,
            ONBOARDING.title_tracking,
        )
    };
    let size = ui.style.font(size);
    TitleStyle {
        family: ui.style.family.clone(),
        size,
        line_height,
        tracking,
        gap: opening.then(|| size / 4.0),
        color: ui.style.text,
        centered: opening,
        right_to_left: ui.right_to_left,
    }
}

/// The opening screen. `mark_bounds` receives where the mark is drawn.
pub(super) fn first_screen(
    ui: &mut Ui<'_, '_>,
    first: &mut FirstScreen,
    widths: Widths,
    mark_bounds: Rc<Cell<Bounds<Pixels>>>,
    lifted: Pose,
) -> AnyElement {
    let now = ui.clock.now;
    let scale = ui.window.scale_factor();
    let [title, body] = onboarding_copy(OnboardingStep::Ignition);
    let title = words(title);
    let mark = div()
        .relative()
        .flex_none()
        .child(first.mark.element(now, scale))
        .child(probe(mark_bounds));
    let buttons = [
        (Control::Begin, OnboardingText::OnboardingBegin),
        (Control::Recommended, OnboardingText::OnboardingRecommended),
        (Control::SkipAll, OnboardingText::OnboardingSkip),
    ]
    .map(|(control, text)| {
        ui.button(ButtonSpec {
            control,
            label: words(text),
            primary: control == Control::Begin,
            enabled: true,
        })
    });
    let screen =
        div()
            .id("onboarding-first")
            .role(Role::Main)
            .aria_label(title.clone())
            .w(px(widths.first))
            .max_h(px(widths.height))
            .overflow_y_scroll()
            .px(INLINE)
            .py(BLOCK)
            .flex()
            .flex_col()
            .items_center()
            .gap(GAP)
            .child(first.mark_part.pose(now).apply(mark))
            .child(div().flex_none().w_full().child(
                Title::new(&first.cache, title, title_style(ui, true)).poses(first.poses(now)),
            ))
            .child(
                first
                    .body
                    .pose(now)
                    .apply(ui.style.body(words(body)).w_full().text_center()),
            )
            .child(
                first.actions.pose(now).apply(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(HALF_GAP)
                        .children(buttons),
                ),
            );
    lifted.apply(screen)
}

/// What the card draws besides the step itself.
pub(super) struct CardParts<'a> {
    pub stage: &'a Stage,
    pub prefs: &'a LayoutPrefs,
    pub expanded: &'a Expanded,
    pub widths: Widths,
    /// Where the pieces are once the card's surface has left them.
    pub lifted: Option<[Pose; 3]>,
    pub can_request_default: bool,
}

/// The card around the current step, and the one it follows.
pub(super) fn card(
    ui: &mut Ui<'_, '_>,
    vm: &Onboarding<'_>,
    card: &Card,
    parts: &CardParts<'_>,
) -> AnyElement {
    let stage = parts.stage;
    let surface = if parts.lifted.is_some() {
        0.0
    } else {
        stage.surface.value(ui.clock.now)
    };
    let radius = card_radius(ui);
    let screens = [
        stage.leaving.as_ref().map(|(panel, part)| {
            let pose = part.pose(ui.clock.now);
            pose.apply(cell(step_panel(ui, vm, panel, parts)))
        }),
        stage
            .panel
            .as_ref()
            .map(|panel| cell(step_panel(ui, vm, panel, parts)).into_any_element()),
    ];
    let [header_pose, body_pose, actions_pose] = parts.lifted.unwrap_or([Pose::REST; 3]);
    let header = header_pose.apply(header(ui, vm, card).opacity(if parts.lifted.is_some() {
        1.0
    } else {
        surface
    }));
    let actions = actions_pose.apply(
        actions(
            ui,
            stage.step,
            parts.can_request_default,
            vm.flow.state.finishing,
        )
        .opacity(if parts.lifted.is_some() { 1.0 } else { surface }),
    );
    let body = body_pose.apply(
        div()
            .id("onboarding-body")
            .min_h_0()
            .flex_shrink(1.0)
            .overflow_y_scroll()
            .track_scroll(&card.scroll)
            .px(INLINE)
            .py(BLOCK)
            .child(
                div()
                    .grid()
                    .grid_cols(1)
                    .children(screens.into_iter().flatten()),
            ),
    );
    div()
        .id(("onboarding-card", stage.step as u64))
        .role(Role::Main)
        .aria_label(announcement(vm))
        .relative()
        .occlude()
        .w(px(parts.widths.card))
        .max_h(px(parts.widths.height))
        .flex()
        .flex_col()
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .border_1()
                .border_color(ui.style.border)
                .bg(ui.style.card)
                .opacity(surface),
        )
        .child(header)
        .child(body)
        .child(actions)
        .into_any_element()
}

pub(super) fn card_radius(ui: &Ui<'_, '_>) -> Pixels {
    ui.cx
        .theme()
        .resolve_radius(rem(ONBOARDING.card_radius_rem))
}

/// Both screens of a step change share one cell, so the card fits the larger.
fn cell(panel: Div) -> Div {
    div().col_start(1).row_start(1).min_w_0().child(panel)
}

/// The step's name as a screen reader announces it on arrival.
fn announcement(vm: &Onboarding<'_>) -> SharedString {
    let title = words(vm.title);
    vm.rail.progress().map_or_else(
        || title.clone(),
        |progress| format!("{}, {title}", words(progress)).into(),
    )
}

fn step_panel(
    ui: &mut Ui<'_, '_>,
    vm: &Onboarding<'_>,
    panel: &Panel,
    parts: &CardParts<'_>,
) -> Div {
    let now = ui.clock.now;
    let [title, body] = onboarding_copy(panel.step);
    let title = panel.title.pose(now).apply(
        div()
            .w_full()
            .pb(rem(ONBOARDING.title_gap_rem) - GAP)
            .child(Title::new(
                &panel.cache,
                words(title),
                title_style(ui, false),
            )),
    );
    let body = panel
        .body
        .pose(now)
        .apply(ui.aligned(ui.style.body(words(body))).w_full());
    let controls =
        steps::controls(ui, panel.step, vm, parts.prefs, parts.expanded).map(|controls| {
            panel
                .controls
                .pose(now)
                .apply(div().w_full().child(controls))
        });
    div()
        .flex()
        .flex_col()
        .gap(GAP)
        .child(title)
        .child(body)
        .children(controls)
}

fn header(ui: &mut Ui<'_, '_>, vm: &Onboarding<'_>, card: &Card) -> Div {
    let back = ui.plain_button(
        ButtonSpec {
            control: Control::Back,
            label: words(OnboardingText::OnboardingBack),
            primary: false,
            enabled: vm.can_go_back,
        },
        ONBOARDING.back_rem,
    );
    let row = ui.row();
    row.flex_none()
        .items_center()
        .mx(INLINE)
        .mt(BLOCK)
        .child(back)
        .child(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .child(rail(ui, vm, card)),
        )
        .children(vm.import_status.map(|status| import_status(ui, vm, status)))
}

fn rail(ui: &Ui<'_, '_>, vm: &Onboarding<'_>, card: &Card) -> Div {
    let dot = || {
        div()
            .size(ONBOARDING.rail_dot)
            .rounded(ONBOARDING.rail_dot / 2.0)
            .bg(ui.style.border)
    };
    ui.row()
        .relative()
        .flex_none()
        .gap(ONBOARDING.rail_gap)
        .children(vm.rail.steps().iter().map(|_| dot()))
        .children(card.rail.map(|rail| {
            let x = px(rail.value(ui.clock.now));
            dot()
                .absolute()
                .top_0()
                .map(|indicator| {
                    if ui.right_to_left {
                        indicator.right(x)
                    } else {
                        indicator.left(x)
                    }
                })
                .w(ONBOARDING.rail_active_width)
                .bg(ui.style.accent)
        }))
}

/// How the import is going, beside the rail.
fn import_status(ui: &Ui<'_, '_>, vm: &Onboarding<'_>, status: OnboardingText<'_>) -> Div {
    let import = &vm.flow.state.import;
    let ring = import
        .fraction
        .filter(|_| import.phase == ImportPhase::Running)
        .map(|fraction| ProgressRing {
            size: rem(1.0),
            stroke: RING_STROKE,
            track: gpui::Rgba::default(),
            fill: ui.style.accent,
            progress: fraction,
            turn: 0.0,
        });
    ui.row()
        .min_w_0()
        .items_center()
        .gap(HALF_GAP)
        .children(ring)
        .child(
            ui.style
                .words(1.0, ui.style.secondary, words(status))
                .min_w_0()
                .truncate(),
        )
}

fn actions(
    ui: &mut Ui<'_, '_>,
    step: OnboardingStep,
    can_request_default: bool,
    finishing: bool,
) -> Div {
    let asks = step == OnboardingStep::DefaultBrowser && can_request_default;
    let last = step == OnboardingStep::Ready;
    let primary = if last {
        OnboardingText::OnboardingStart
    } else if asks {
        OnboardingText::OnboardingMakeDefault
    } else {
        OnboardingText::OnboardingNext
    };
    let secondary = if asks {
        OnboardingText::OnboardingNotNow
    } else {
        OnboardingText::OnboardingSkip
    };
    let skip = (!last).then(|| {
        ui.button(ButtonSpec {
            control: Control::Secondary,
            label: words(secondary),
            primary: false,
            enabled: !finishing,
        })
    });
    let next = ui.button(ButtonSpec {
        control: Control::Primary,
        label: words(primary),
        primary: true,
        enabled: !finishing,
    });
    ui.row()
        .flex_none()
        .justify_end()
        .gap(HALF_GAP)
        .px(INLINE)
        .pb(BLOCK)
        .children(skip)
        .child(next)
}

//! Setup's controls: who they are, their focus, their hover growth and where
//! they were last drawn.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{App, Bounds, ElementId, FocusHandle, IntoElement, Pixels, canvas};
use kr_core::{
    core::ids::{ImportSourceId, SearchEngineId},
    model::{onboarding::ImportData, settings::LayoutChoice},
};
use kr_ui::tokens::{motion::curves, settings::ONBOARDING};

use super::motion::{Clock, Tween};

/// Everything the user can press or focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Control {
    Begin,
    Recommended,
    SkipAll,
    Back,
    Secondary,
    Primary,
    Layout(LayoutChoice),
    Side,
    /// System, light and dark.
    Scheme(usize),
    /// A colour preset, by its permanent index.
    Preset(usize),
    AddPoint,
    RemovePoint,
    Harmony,
    /// The page, while it is the colour field.
    Field,
    /// A profile to import, or starting fresh.
    Source(Option<ImportSourceId>),
    Item(ImportData),
    Engine(SearchEngineId),
    /// The privacy choices as a whole. Only its place matters.
    Privacy,
    Relaunch,
}

impl Control {
    pub(super) fn id(self) -> ElementId {
        let (name, index): (&'static str, u64) = match self {
            Self::Begin => ("onboarding-begin", 0),
            Self::Recommended => ("onboarding-recommended", 0),
            Self::SkipAll => ("onboarding-skip-all", 0),
            Self::Back => ("onboarding-back", 0),
            Self::Secondary => ("onboarding-secondary", 0),
            Self::Primary => ("onboarding-primary", 0),
            Self::Layout(choice) => ("onboarding-layout", choice as u64),
            Self::Side => ("onboarding-side", 0),
            Self::Scheme(index) => ("onboarding-scheme", index as u64),
            Self::Preset(index) => ("onboarding-preset", index as u64),
            Self::AddPoint => ("onboarding-add-point", 0),
            Self::RemovePoint => ("onboarding-remove-point", 0),
            Self::Harmony => ("onboarding-harmony", 0),
            Self::Field => ("onboarding-field", 0),
            Self::Source(None) => ("onboarding-fresh", 0),
            Self::Source(Some(id)) => ("onboarding-source", id.get()),
            Self::Item(item) => ("onboarding-item", item as u64),
            Self::Engine(id) => ("onboarding-engine", id.get()),
            Self::Privacy => ("onboarding-privacy", 0),
            Self::Relaunch => ("onboarding-relaunch", 0),
        };
        (name, index).into()
    }

    /// Whether Enter presses the control itself instead of continuing.
    pub(super) const fn is_button(self) -> bool {
        matches!(
            self,
            Self::Begin
                | Self::Recommended
                | Self::SkipAll
                | Self::Back
                | Self::Secondary
                | Self::Primary
                | Self::Scheme(_)
                | Self::Preset(_)
                | Self::AddPoint
                | Self::RemovePoint
                | Self::Harmony
                | Self::Relaunch
        )
    }

    /// Whether the control scrolls with the step it belongs to.
    pub(super) const fn scrolls(self) -> bool {
        !matches!(
            self,
            Self::Begin
                | Self::Recommended
                | Self::SkipAll
                | Self::Back
                | Self::Secondary
                | Self::Primary
                | Self::Field
        )
    }

    const fn hover_ms(self) -> f32 {
        if matches!(self, Self::Layout(_) | Self::Source(_) | Self::Engine(_)) {
            ONBOARDING.card_scale_ms
        } else {
            ONBOARDING.button_scale_ms
        }
    }
}

struct State {
    focus: FocusHandle,
    hovered: bool,
    hover: Tween,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

/// What a control needs to draw itself this frame.
pub(super) struct Drawn {
    pub focus: FocusHandle,
    pub hovered: bool,
    /// Hover growth, from 0 to 1.
    pub hover: f32,
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
}

/// Every control drawn so far, so focus and hover follow it across renders.
#[derive(Default)]
pub(super) struct Controls(HashMap<Control, State>);

impl Controls {
    fn state(&mut self, control: Control, now: Instant, cx: &App) -> &mut State {
        self.0.entry(control).or_insert_with(|| State {
            focus: cx.focus_handle().tab_stop(true),
            hovered: false,
            hover: Tween::rest(0.0, now),
            bounds: Rc::default(),
        })
    }

    pub(super) fn draw(&mut self, control: Control, now: Instant, cx: &App) -> Drawn {
        let state = self.state(control, now, cx);
        Drawn {
            focus: state.focus.clone(),
            hovered: state.hovered,
            hover: state.hover.value(now),
            bounds: Rc::clone(&state.bounds),
        }
    }

    pub(super) fn focus(&mut self, control: Control, now: Instant, cx: &App) -> FocusHandle {
        self.state(control, now, cx).focus.clone()
    }

    /// The control `focused` accepts, if it is one of these.
    pub(super) fn find(&self, focused: impl Fn(&FocusHandle) -> bool) -> Option<Control> {
        self.0
            .iter()
            .find(|(_, state)| focused(&state.focus))
            .map(|(control, _)| *control)
    }

    pub(super) fn hover(&mut self, control: Control, hovered: bool, clock: Clock, cx: &App) {
        let state = self.state(control, clock.now, cx);
        state.hovered = hovered;
        let grown = hovered && clock.animate;
        state.hover.retarget(
            f32::from(u8::from(grown)),
            control.hover_ms(),
            0.0,
            curves::WINUI_TRANSITION,
            clock,
        );
    }

    /// Where the control was last drawn, in window coordinates.
    pub(super) fn bounds(&self, control: Control) -> Option<Bounds<Pixels>> {
        self.0
            .get(&control)
            .map(|state| state.bounds.get())
            .filter(|bounds| bounds.size.width > Pixels::ZERO)
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.0.values().any(|state| state.hover.moving(now))
    }
}

/// Records the bounds of its positioned parent.
pub(super) fn probe(bounds: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |at, _, _| bounds.set(at), |_, (), _, _| ())
        .absolute()
        .inset_0()
}

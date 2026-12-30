//! First-run setup over the whole window: the page it paints, the card that
//! asks each question, and the hand-off to the browser
//! (`onboarding_view.cpp`, `onboarding_moments.cpp`).
//!
//! The state decides which step shows and what every answer does; this view
//! draws it, keeps its motion and reports what the user pressed. Everything
//! that moves is sampled once per frame from one [`Clock`], and nothing asks
//! for another frame once it has settled.

use std::{cell::Cell, collections::HashSet, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, Pixels, Role, Subscription,
    Window, div, px, relative,
};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::PrivacyFeatureId,
    },
    model::{
        onboarding::{OnboardingAction, OnboardingOutcome, OnboardingStep},
        settings::LayoutChoice,
        window::WindowFlag,
        workspace_theme::ThemeEdit,
    },
    presentation::{
        onboarding::{Onboarding, present_onboarding, steps::onboarding_copy},
        privacy_features::PrivacyFeatureRows,
    },
};
use kr_ui::{ActiveTheme as _, tokens::chrome::Radii};

use crate::{
    ShellSession,
    chrome::tooltip::tooltip_dismiss,
    host::ChromeSurface,
    settings::privacy::ConfirmationFocus,
    sync::{Place, SyncPanel},
};

mod card;
mod choice;
mod controls;
mod field;
mod finish;
mod flight;
mod ghost;
mod mark;
mod motion;
mod page;
mod part;
mod stage;
mod steps;
mod style;
mod title;
mod ui;

use card::{Card, CardParts, Layer, Widths, card, card_radius, first_screen, floating};
use controls::{Control, Controls};
use field::Field;
use finish::Exit;
use flight::Flight;
use ghost::Ghost;
use motion::Clock;
use page::{Backdrop, Page};
use part::Pose;
use stage::{Stage, Turn};
use style::OnboardingStyle;
use title::word_count;
use ui::{Ui, words};

/// WinUI's line height for text that doesn't set its own.
const LINE_HEIGHT: f32 = 1.33;

/// The privacy features whose details are open.
type Expanded = HashSet<PrivacyFeatureId>;

/// The question a privacy feature asks before it turns on.
struct Confirmation {
    feature: PrivacyFeatureId,
    focus: ConfirmationFocus,
    /// Where focus goes back to.
    before: Option<FocusHandle>,
}

pub(crate) struct OnboardingView {
    session: Entity<ShellSession>,
    root: FocusHandle,
    controls: Controls,
    open_serial: Option<u32>,
    stage: Option<Stage>,
    page: Option<Page>,
    ghost: Ghost,
    field: Field,
    card: Card,
    flight: Flight,
    exit: Option<Exit>,
    /// The setup was handed back; its window is on its way out.
    closed: bool,
    mark_bounds: Rc<Cell<Bounds<Pixels>>>,
    privacy: Rc<PrivacyFeatureRows>,
    privacy_revision: Option<u64>,
    expanded: Expanded,
    sync: Entity<SyncPanel>,
    confirmation: Option<Confirmation>,
    /// The newest layout change, and whether its outline is still settling.
    morph: (u32, bool),
    /// The control that had focus when this view last drew.
    focused: Option<Control>,
    /// Whether the browser window was active then.
    active: bool,
    _subscriptions: [Subscription; 3],
}

/// What happens to the outline of a layout that isn't chosen yet.
#[derive(Clone, Copy, Default)]
enum Preview {
    #[default]
    Keep,
    Show(LayoutChoice),
    Clear,
}

/// What a render found has to happen once it is over.
#[derive(Default)]
struct After {
    settled: Option<u32>,
    close: bool,
    /// Takes the keyboard for this window.
    take_keyboard: bool,
    /// Moves focus to a new step's first control.
    focus: Option<(u32, Control)>,
    preview: Preview,
}

fn to_rect(bounds: Bounds<Pixels>, client: Rect) -> Rect {
    Rect {
        x: client.x + f32::from(bounds.origin.x),
        y: client.y + f32::from(bounds.origin.y),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
    }
}

impl OnboardingView {
    pub(crate) fn new(session: Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let now = Instant::now();
        let (signal, backdrop) = {
            let session = session.read(cx);
            (
                session.onboarding_signal(),
                session.backdrop_entity(ChromeSurface::Onboarding),
            )
        };
        let subscriptions = [
            cx.observe(&signal, |_, _, cx| cx.notify()),
            cx.observe(&backdrop, |_, _, cx| cx.notify()),
            // Layout changes only reach the session itself.
            cx.observe(&session, |_, _, cx| cx.notify()),
        ];
        let sync = {
            let view = cx.weak_entity();
            let place = Place::Setup(Rc::new(move |window, cx| {
                drop(view.update(cx, |view, cx| {
                    view.focus_control(Control::Primary, window, cx);
                }));
            }));
            let session = session.downgrade();
            cx.new(|cx| SyncPanel::new(session, place, cx))
        };
        Self {
            session,
            root: cx.focus_handle(),
            controls: Controls::default(),
            open_serial: None,
            stage: None,
            page: None,
            ghost: Ghost::new(now),
            field: Field::new(),
            card: Card::new(),
            flight: Flight::new(0),
            exit: None,
            closed: false,
            mark_bounds: Rc::default(),
            privacy: Rc::default(),
            privacy_revision: None,
            expanded: Expanded::default(),
            sync,
            confirmation: None,
            morph: (0, false),
            focused: None,
            active: false,
            _subscriptions: subscriptions,
        }
    }

    /// Changes the setup through the session, after the event that asked.
    fn answer(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        if self.exit.is_some() {
            return;
        }
        let session = self.session.downgrade();
        cx.defer(move |cx| drop(session.update(cx, change)));
    }

    fn act(&self, action: OnboardingAction, cx: &mut Context<Self>) {
        self.answer(cx, move |session, cx| {
            session.run_onboarding_action(action, cx);
        });
    }

    fn edit_theme(&self, edit: ThemeEdit, control: Control, cx: &mut Context<Self>) {
        let client = self.session.read(cx).window_state().client;
        let origin = self.controls.bounds(control).map_or_else(
            || Point {
                x: client.x + client.width / 2.0,
                y: client.y + client.height / 2.0,
            },
            |bounds| {
                let rect = to_rect(bounds, client);
                Point {
                    x: rect.x + rect.width / 2.0,
                    y: rect.y + rect.height / 2.0,
                }
            },
        );
        self.answer(cx, move |session, cx| {
            session.edit_onboarding_theme(edit, origin, cx);
        });
    }

    /// Whether the default browser step still offers to ask Windows.
    fn asks_for_default(&self, cx: &Context<Self>) -> bool {
        let flow = self.session.read(cx).store().onboarding_flow();
        flow.state.step == OnboardingStep::DefaultBrowser && steps::can_request_default(flow)
    }

    /// Runs what a control stands for.
    fn activate(&self, control: Control, cx: &mut Context<Self>) {
        tooltip_dismiss(cx);
        match control {
            Control::Begin => self.act(OnboardingAction::Next, cx),
            Control::Recommended => self.act(OnboardingAction::Recommended, cx),
            Control::SkipAll => self.act(OnboardingAction::Skip, cx),
            Control::Back => self.act(OnboardingAction::Back, cx),
            Control::Secondary => {
                // "Not now" moves on without asking.
                let action = if self.asks_for_default(cx) {
                    OnboardingAction::Next
                } else {
                    OnboardingAction::Skip
                };
                self.act(action, cx);
            }
            Control::Primary => {
                let step = self.session.read(cx).onboarding().step;
                if self.asks_for_default(cx) {
                    self.answer(cx, ShellSession::request_onboarding_default);
                } else if step == OnboardingStep::Ready {
                    self.act(OnboardingAction::Finish, cx);
                } else {
                    self.act(OnboardingAction::Next, cx);
                }
            }
            Control::Layout(choice) => {
                self.answer(cx, move |session, cx| {
                    session.choose_onboarding_layout(choice, cx);
                });
            }
            Control::Side => {
                let right = self
                    .session
                    .read(cx)
                    .layout_prefs()
                    .flags
                    .has(kr_core::model::layout::LayoutFlag::SidebarRight);
                self.answer(cx, move |session, cx| {
                    session.choose_onboarding_side(!right, cx);
                });
            }
            Control::Scheme(index) => {
                if let Some(scheme) = steps::SCHEMES.get(index) {
                    self.edit_theme(ThemeEdit::Scheme(*scheme), control, cx);
                }
            }
            Control::Preset(index) => self.edit_theme(ThemeEdit::Preset(index), control, cx),
            Control::AddPoint => {
                self.edit_theme(ThemeEdit::AddPoint(Point::default()), control, cx);
            }
            Control::RemovePoint => self.edit_theme(ThemeEdit::RemovePoint(0), control, cx),
            Control::Harmony => self.edit_theme(ThemeEdit::CycleHarmony, control, cx),
            Control::Source(source) => {
                self.answer(cx, move |session, cx| {
                    session.choose_onboarding_import(source, cx);
                });
            }
            Control::Item(item) => {
                let draft = &self.session.read(cx).onboarding().draft;
                let enabled = !draft.import_items.has(item);
                self.answer(cx, move |session, cx| {
                    session.toggle_onboarding_import(item, enabled, cx);
                });
            }
            Control::Engine(engine) => {
                self.answer(cx, move |session, cx| {
                    session.choose_onboarding_search(engine, cx);
                });
            }
            Control::Relaunch => {
                self.answer(cx, |session, cx| session.relaunch_for_privacy(cx));
            }
            Control::Field | Control::Privacy => {}
        }
    }

    fn clock(cx: &Context<Self>) -> Clock {
        let theme = cx.theme();
        Clock {
            now: Instant::now(),
            speed: theme.customization.motion_speed.scale(),
            animate: theme.animations_enabled(cx),
        }
    }

    fn hover(&mut self, control: Control, hovered: bool, cx: &mut Context<Self>) {
        self.controls.hover(control, hovered, Self::clock(cx), cx);
        if let Control::Layout(choice) = control {
            let preview = hovered.then_some(choice);
            self.answer(cx, move |session, cx| {
                session.hover_onboarding_layout(preview, cx);
            });
        }
        cx.notify();
    }

    fn focus_control(&mut self, control: Control, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.controls.focus(control, Instant::now(), cx);
        window.focus(&handle, cx);
    }

    /// Opens or closes a privacy feature's details.
    fn expand(&mut self, feature: PrivacyFeatureId, cx: &mut Context<Self>) {
        if !self.expanded.remove(&feature) {
            self.expanded.insert(feature);
        }
        cx.notify();
    }

    fn confirm(&self, feature: PrivacyFeatureId, accepted: bool, cx: &mut Context<Self>) {
        self.answer(cx, move |session, cx| {
            session.confirm_privacy_feature(feature, accepted, cx);
        });
    }

    /// Follows the state's open question, with focus kept inside it.
    fn follow_confirmation(
        &mut self,
        feature: Option<PrivacyFeatureId>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        if self.confirmation.as_ref().map(|open| open.feature) == feature {
            return;
        }
        let before = self
            .confirmation
            .take()
            .map_or_else(|| window.focused(cx), |open| open.before);
        if let Some(feature) = feature {
            let focus = ConfirmationFocus {
                cancel: cx.focus_handle().tab_stop(true),
                enable: cx.focus_handle().tab_stop(true),
            };
            // The safe answer is the default one.
            let cancel = focus.cancel.clone();
            window.on_next_frame(move |window, cx| window.focus(&cancel, cx));
            self.confirmation = Some(Confirmation {
                feature,
                focus,
                before,
            });
        } else if let Some(before) = before {
            window.on_next_frame(move |window, cx| window.focus(&before, cx));
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.exit.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        if let Some(open) = &self.confirmation {
            let on_cancel = open.focus.cancel.is_focused(window);
            let on_button = on_cancel || open.focus.enable.is_focused(window);
            if key == "tab" {
                let next = if on_cancel {
                    &open.focus.enable
                } else {
                    &open.focus.cancel
                };
                window.focus(next, cx);
            } else if key == "escape" || (key == "enter" && !on_button) {
                self.confirm(open.feature, false, cx);
            }
            cx.stop_propagation();
            return;
        }
        let focused = self.controls.find(|handle| handle.is_focused(window));
        let typing = self.sync.read(cx).typing(window, cx);
        if key == "tab" && !modifiers.control && !modifiers.alt && !modifiers.platform {
            if modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        } else if key == "escape" && plain {
            if !event.is_held && !self.leave_sync(typing, window, cx) {
                self.act(OnboardingAction::Skip, cx);
            }
        } else if key == "left" && modifiers.alt && !modifiers.control && !modifiers.shift {
            if !event.is_held {
                self.act(OnboardingAction::Back, cx);
            }
        } else if key == "enter" && plain {
            // A focused button answers its own release, and so does anything
            // that is not one of setup's controls.
            let elsewhere =
                focused.is_none() && window.focused(cx).is_some_and(|handle| handle != self.root);
            if !event.is_held && !elsewhere && !focused.is_some_and(Control::is_button) {
                self.press_primary(cx);
            }
        } else if key != "space" || !plain || typing {
            return;
        }
        cx.stop_propagation();
    }

    /// Escape steps out of what the sync step has open before it skips setup.
    fn leave_sync(&mut self, typing: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sync = self.sync.clone();
        if sync.update(cx, |panel, cx| panel.close_question(window, cx)) {
            return true;
        }
        if typing {
            self.focus_control(Control::Primary, window, cx);
        }
        typing
    }

    fn press_primary(&self, cx: &mut Context<Self>) {
        let opening = self.session.read(cx).onboarding().step == OnboardingStep::Ignition;
        self.activate(
            if opening {
                Control::Begin
            } else {
                Control::Primary
            },
            cx,
        );
    }

    /// Starts over for a newly opened setup.
    fn reopen(&mut self, serial: u32, now: Instant) {
        self.open_serial = Some(serial);
        self.stage = None;
        self.page = None;
        self.ghost = Ghost::new(now);
        self.field.reset();
        self.card = Card::new();
        self.flight = Flight::new(0);
        self.exit = None;
        self.closed = false;
        self.expanded.clear();
        self.morph = (0, false);
    }

    /// Runs what the render left to do, outside it.
    fn finish_render(&self, after: &After, window: &mut Window, cx: &mut Context<Self>) {
        let After {
            settled,
            close,
            take_keyboard,
            focus,
            preview,
        } = *after;
        if let Some((serial, control)) = focus {
            // The new step's controls are in the tree only from the next frame.
            cx.on_next_frame(window, move |view, window, cx| {
                let current = view
                    .stage
                    .as_ref()
                    .is_some_and(|stage| stage.serial() == serial);
                if current && view.exit.is_none() && view.confirmation.is_none() {
                    view.focus_control(control, window, cx);
                }
            });
        }
        let outlines = !matches!(preview, Preview::Keep);
        if settled.is_none() && !close && !take_keyboard && !outlines {
            return;
        }
        let session = self.session.downgrade();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| {
                if let Some(serial) = settled {
                    session.settle_onboarding_morph(serial, cx);
                }
                match preview {
                    Preview::Keep => {}
                    Preview::Show(layout) => session.hover_onboarding_layout(Some(layout), cx),
                    Preview::Clear => session.hover_onboarding_layout(None, cx),
                }
                if close {
                    session.close_onboarding(cx);
                } else if take_keyboard {
                    session.focus_onboarding(cx);
                }
            }));
        });
    }

    /// Where an answer leaves from: the choice that gave it, else the card.
    fn flight_source(&self, vm: &Onboarding<'_>, client: Rect) -> Rect {
        let source = self.stage.as_ref().and_then(|stage| match stage.step {
            OnboardingStep::Import => vm
                .flow
                .state
                .draft
                .import_source
                .map(|id| Control::Source(Some(id))),
            OnboardingStep::Search => vm.engine.map(Control::Engine),
            OnboardingStep::Privacy => Some(Control::Privacy),
            OnboardingStep::Ignition
            | OnboardingStep::Shape
            | OnboardingStep::Color
            | OnboardingStep::Sync
            | OnboardingStep::DefaultBrowser
            | OnboardingStep::Ready => None,
        });
        source
            .and_then(|control| self.controls.bounds(control))
            .map_or(self.card.rect, |bounds| to_rect(bounds, client))
    }

    /// Takes the state's newest answer to every moving piece.
    fn follow(
        &mut self,
        vm: &Onboarding<'_>,
        session: &ShellSession,
        style: &OnboardingStyle,
        clock: Clock,
        cx: &Context<Self>,
    ) -> After {
        let mut after = After::default();
        let state = vm.flow.state;
        let layout = session.layout();
        let client = session.window_state().client;
        let motion = &cx.theme().motion;
        let (fast, normal, slow) = (motion.fast_ms, motion.normal_ms, motion.slow_ms);
        let painting = state.step == OnboardingStep::Color;

        let page = self
            .page
            .get_or_insert_with(|| Page::new(state.reveal.serial, clock.now));
        page.follow(
            Backdrop::newest(session, style, cx),
            (state.reveal.serial, state.reveal.origin),
            painting,
            clock,
            slow,
        );
        if painting && !state.finishing {
            self.field.follow(vm.color.theme, vm.color.field, clock);
        } else {
            self.field.reset();
        }

        let ghost = vm.shape.ghost.as_ref().filter(|_| !state.finishing);
        self.ghost.follow(ghost, &layout, client, fast, clock);
        if state.chrome_veiled && state.morph_serial != self.morph.0 {
            self.morph = (state.morph_serial, true);
        }
        if self.morph.1 && !self.ghost.moving(clock.now) {
            self.morph.1 = false;
            after.settled = Some(self.morph.0);
        }

        // An answer leaves from the step that gave it, so before the turn.
        if self.flight.is_new(&state.flight) {
            let from = self.flight_source(vm, client);
            let landing = state
                .landing(state.flight.target)
                .map(|landing| landing.bounds);
            self.flight
                .start(&state.flight, from, landing, clock, (fast, slow));
        }

        let [title, _] = onboarding_copy(OnboardingStep::Ignition);
        let turn = Turn {
            step: state.step,
            serial: state.step_serial,
            direction: state.direction,
            right_to_left: session.store().window().right_to_left,
            words: word_count(&words(title)),
        };
        let first_control = (state.step_serial, steps::first_control(state.step, vm));
        if let Some(stage) = &mut self.stage {
            stage.follow_veil(state.step, state.chrome_veiled, normal, clock);
            if !stage.is_current(&turn) {
                stage.turn(&turn, clock);
                self.card.turn();
                after.focus = Some(first_control);
            }
        } else {
            self.stage = Some(Stage::open(&turn, clock));
            after.focus = Some(first_control);
        }
        self.card.follow_rail(&vm.rail, clock);
        after
    }
}

impl Render for OnboardingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = self.session.clone();
        {
            let privacy = entity.read(cx).store().privacy_features();
            if self.privacy_revision != Some(privacy.revision) {
                let mut rows = PrivacyFeatureRows::default();
                rows.rebuild(privacy);
                self.privacy = Rc::new(rows);
                self.privacy_revision = Some(privacy.revision);
            }
        }
        let asked = {
            let store = entity.read(cx).store();
            let state = store.onboarding();
            store
                .privacy_features()
                .confirmation
                .filter(|_| state.open && !state.finishing && state.step == OnboardingStep::Privacy)
        };
        self.follow_confirmation(asked, window, cx);

        let clock = Self::clock(cx);
        let now = clock.now;
        let rows = Rc::clone(&self.privacy);
        let (screen, after, moving) = {
            let session = entity.read(cx);
            let store = session.store();
            let layout = session.layout();
            let workspace = store
                .themes()
                .theme_for(store.workspaces().active(), store.onboarding());
            let flow = store.onboarding_flow();
            let Some(vm) = present_onboarding(flow, &rows, store.window(), &layout, workspace)
            else {
                return div().into_any_element();
            };
            if self.open_serial != Some(flow.state.open_serial) {
                self.reopen(flow.state.open_serial, now);
            }
            let style = OnboardingStyle::resolve(store.window().theme.accent, cx);
            let mut after = self.follow(&vm, session, &style, clock, cx);
            let screen = self.compose(&vm, session, &style, clock, window, cx);

            let active = session.window_state().flags.has(WindowFlag::Active);
            after.take_keyboard = active && !self.active;
            self.active = active;
            if self.exit.as_ref().is_some_and(|exit| exit.done(now)) && !self.closed {
                self.closed = true;
                after.close = true;
            }

            let focused = self.controls.find(|handle| handle.is_focused(window));
            if focused != self.focused {
                let layout_of = |control| match control {
                    Some(Control::Layout(choice)) => Some(choice),
                    _ => None,
                };
                if let Some(layout) = layout_of(focused) {
                    after.preview = Preview::Show(layout);
                } else if layout_of(self.focused).is_some() {
                    after.preview = Preview::Clear;
                }
                if window.last_input_was_keyboard()
                    && let Some(control) = focused.filter(|control| control.scrolls())
                    && let Some(bounds) = self.controls.bounds(control)
                {
                    self.card.reveal(bounds);
                }
                self.focused = focused;
            }
            let moving = self.step(now);
            (screen, after, moving)
        };
        if moving {
            window.request_animation_frame();
        }
        if let Some(first) = self.stage.as_mut().and_then(|stage| stage.first.as_mut()) {
            let spent = first.mark.take_spent();
            if !spent.is_empty() {
                window.on_next_frame(move |window, _| {
                    for image in spent {
                        if let Err(error) = window.drop_image(image) {
                            log::warn!("onboarding: a mark frame could not be freed: {error}");
                        }
                    }
                });
            }
        }
        self.finish_render(&after, window, cx);
        screen
            .on_key_down(cx.listener(Self::on_key))
            .into_any_element()
    }
}

impl OnboardingView {
    /// Advances everything that moves, and says whether anything still does.
    fn step(&mut self, now: Instant) -> bool {
        // Every piece advances, so none of these may short-circuit.
        let mut moving = self.stage.as_mut().is_some_and(|stage| stage.step(now));
        moving |= self.flight.step(now);
        moving |= self.page.as_ref().is_some_and(|page| page.moving(now));
        moving |= self.ghost.moving(now);
        moving |= self.morph.1;
        moving |= self.field.moving(now);
        moving |= self.card.moving(now);
        moving |= self.controls.moving(now);
        moving |= self.exit.as_ref().is_some_and(|exit| !exit.done(now));
        moving
    }

    /// Draws the layers, bottom to top.
    fn compose(
        &mut self,
        vm: &Onboarding<'_>,
        session: &ShellSession,
        style: &OnboardingStyle,
        clock: Clock,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let now = clock.now;
        let state = vm.flow.state;
        let client = session.window_state().client;
        let layout = session.layout();
        let area = if layout.card.is_empty() {
            client
        } else {
            layout.card
        };
        let widths = Widths::new(client);
        let theme = cx.theme();
        let shadows = theme.customization.show_shadows;
        let ghost_radius = theme.resolve_radius(Radii::KRYPTON.card);
        let mut ui = Ui {
            controls: &mut self.controls,
            style,
            session,
            clock,
            right_to_left: session.store().window().right_to_left,
            window,
            cx,
        };

        if state.finishing && self.exit.is_none() {
            let radius = f32::from(card_radius(&ui));
            self.exit = Some(Exit::new(
                state.outcome == OnboardingOutcome::Completed,
                (self.card.rect, radius),
                &vm.ready_target,
                clock,
            ));
        }
        let exit = self.exit.as_ref();
        let lifted = exit.and_then(|exit| exit.poses(now));
        let behind = exit.map_or(1.0, |exit| exit.backdrop(now));

        let field = (state.step == OnboardingStep::Color && !state.finishing)
            .then(|| self.field.element(&mut ui, vm, area));
        let page = self.page.as_ref().map(|page| {
            page.element(client, area, px(layout.card_radius), style, now, field)
                .opacity(behind)
        });

        let mut screens = Vec::new();
        let mut veil = None;
        if let Some(stage) = &mut self.stage {
            let opacity = stage.veil.value(now) * behind;
            let bloom = stage
                .first
                .as_ref()
                .and_then(|first| first.bloom)
                .map(|bloom| {
                    let mark = to_rect(self.mark_bounds.get(), client);
                    let center = Point {
                        x: mark.x + mark.width / 2.0,
                        y: mark.y + mark.height / 2.0,
                    };
                    (center, bloom.value(now))
                });
            veil = self
                .page
                .as_ref()
                .filter(|_| opacity > 0.0)
                .map(|page| page.veil(client, style, bloom).opacity(opacity));

            let layer = |step, current| Layer {
                step,
                current,
                client,
                layout,
                clock,
            };
            let opening = stage.step == OnboardingStep::Ignition;
            if let Some(first) = &mut stage.first {
                let lifted = lifted.map_or(Pose::REST, |[_, body, _]| body);
                let bounds = Rc::clone(&self.mark_bounds);
                let content = first_screen(&mut ui, first, widths, bounds, lifted);
                let layer = layer(OnboardingStep::Ignition, opening);
                screens.push(floating(content, &layer, cx).into_any_element());
            }
            if stage.panel.is_some() || stage.leaving.is_some() {
                let parts = CardParts {
                    stage,
                    expanded: &self.expanded,
                    sync: &self.sync,
                    widths,
                    lifted,
                    can_request_default: steps::can_request_default(vm.flow),
                };
                let content = card(&mut ui, vm, &self.card, &parts);
                // A fading card stays where its last question was.
                let step = stage
                    .panel
                    .as_ref()
                    .or_else(|| stage.leaving.as_ref().map(|(panel, _)| panel))
                    .map_or(stage.step, |panel| panel.step);
                screens.push(floating(content, &layer(step, !opening), cx).into_any_element());
            } else {
                self.card.hide();
            }
        }

        let surface = exit.and_then(|exit| exit.surface(client, style, shadows, now));
        let flight = self.flight.element(&ui, client);
        let ghost = self.ghost.element(client, ghost_radius, style, now);
        let question = self.confirmation.as_ref().and_then(|open| {
            let feature = vm.privacy.confirmation?;
            Some(steps::confirmation(
                feature,
                &open.focus,
                &cx.weak_entity(),
                cx,
            ))
        });
        div()
            .id("onboarding")
            .role(Role::Group)
            .track_focus(&self.root)
            // A press beside the controls leaves focus where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(style.family.clone())
            .text_size(style.font(1.0))
            .line_height(relative(LINE_HEIGHT))
            .text_color(style.text)
            .opacity(exit.map_or(1.0, |exit| exit.root(now)))
            .children(page)
            .children(veil)
            .children(ghost)
            .children(surface)
            .children(screens)
            .children(flight)
            .children(question)
    }
}

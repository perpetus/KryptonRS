//! Which screen setup shows, and how one gives way to the next
//! (`ShowMoment`, `PlayIgnition` and `Veil` in `onboarding_view.cpp`).

use std::{array, time::Instant};

use kr_core::{model::onboarding::OnboardingStep, state::onboarding_state::OnboardingDirection};
use kr_ui::tokens::{motion::curves, settings::ONBOARDING};

use super::{
    mark::Mark,
    motion::{Clock, Tween},
    part::{Part, Pose, Recede},
    title::TitleCache,
};

/// A step's words and controls.
pub(super) struct Panel {
    pub step: OnboardingStep,
    pub title: Part,
    pub body: Part,
    pub controls: Part,
    pub cache: TitleCache,
}

impl Panel {
    fn resting(step: OnboardingStep) -> Self {
        Self {
            step,
            title: Part::Rest,
            body: Part::Rest,
            controls: Part::Rest,
            cache: TitleCache::default(),
        }
    }

    /// The words arrive from `shift`, then the controls appear in place.
    fn rising(step: OnboardingStep, shift: f32, delay_ms: f32, clock: Clock) -> Self {
        let [title, body, controls] = array::from_fn(|index| {
            let from = if index < 2 { (shift, 0.0) } else { (0.0, 0.0) };
            let stagger = ONBOARDING.rise_stagger_ms * index as f32;
            Part::rise(
                from,
                curves::ONBOARDING_RISE_SPRING,
                delay_ms + stagger,
                clock,
            )
        });
        Self {
            title,
            body,
            controls,
            ..Self::resting(step)
        }
    }

    fn parts(&mut self) -> [&mut Part; 3] {
        [&mut self.title, &mut self.body, &mut self.controls]
    }
}

/// The opening screen: the mark, the welcome and the ways in.
pub(super) struct FirstScreen {
    pub mark: Mark,
    pub mark_part: Part,
    pub words: Vec<Part>,
    pub body: Part,
    pub actions: Part,
    /// The theme spreading out of the mark, until it covers the window.
    pub bloom: Option<Tween>,
    pub cache: TitleCache,
}

impl FirstScreen {
    /// Draws the mark, then raises the words and the buttons.
    fn play(words: usize, clock: Clock) -> Self {
        let mut mark = Mark::new(clock.now);
        mark.draw(clock);
        let rest = ONBOARDING
            .word_stagger_ms
            .mul_add(words as f32, ONBOARDING.word_delay_ms)
            + ONBOARDING.action_delay_ms;
        let action = |delay_ms| {
            Part::rise(
                (0.0, f32::from(ONBOARDING.action_rise)),
                curves::ONBOARDING_ACTION_SPRING,
                delay_ms,
                clock,
            )
        };
        Self {
            mark,
            mark_part: Part::Rest,
            words: (0..words)
                .map(|index| {
                    Part::rise(
                        (0.0, f32::from(ONBOARDING.word_rise)),
                        curves::ONBOARDING_WORD_SPRING,
                        ONBOARDING
                            .word_stagger_ms
                            .mul_add(index as f32, ONBOARDING.word_delay_ms),
                        clock,
                    )
                })
                .collect(),
            body: action(rest),
            actions: action(rest + ONBOARDING.rise_stagger_ms),
            bloom: clock.animate.then(|| {
                Tween::run(
                    0.0,
                    1.0,
                    ONBOARDING.bloom_ms,
                    ONBOARDING.word_delay_ms,
                    curves::ONBOARDING_EASE_OUT,
                    clock,
                )
            }),
            cache: TitleCache::default(),
        }
    }

    /// Lifts everything away together, and says how long that takes.
    fn leave(&mut self, clock: Clock) -> f32 {
        let mut index = 0.0;
        let mut lift = |part: &mut Part| {
            *part = part.leave(lift_away(index), clock);
            index += 1.0;
        };
        lift(&mut self.mark_part);
        self.words.iter_mut().for_each(&mut lift);
        lift(&mut self.body);
        lift(&mut self.actions);
        ONBOARDING
            .exit_stagger_ms
            .mul_add(index, ONBOARDING.exit_ms)
    }

    pub(super) fn poses(&self, now: Instant) -> Vec<Pose> {
        self.words.iter().map(|word| word.pose(now)).collect()
    }

    fn step(&mut self, now: Instant) -> bool {
        if self.bloom.is_some_and(|bloom| !bloom.moving(now)) {
            self.bloom = None;
        }
        // Every part advances, so none of these may short-circuit.
        let mut moving = self.mark.moving(now);
        moving |= self.bloom.is_some();
        moving |= self.mark_part.step(now);
        for word in &mut self.words {
            moving |= word.step(now);
        }
        moving |= self.body.step(now);
        moving |= self.actions.step(now);
        moving
    }
}

/// How the `index`th piece of a screen lifts away.
pub(super) fn lift_away(index: f32) -> Recede {
    Recede {
        ms: ONBOARDING.exit_ms,
        delay_ms: ONBOARDING.exit_stagger_ms * index,
        curve: curves::ONBOARDING_EASE_IN,
        to: (0.0, f32::from(ONBOARDING.exit_rise)),
    }
}

/// A step change, as the state reports it.
pub(super) struct Turn {
    pub step: OnboardingStep,
    pub serial: u32,
    pub direction: OnboardingDirection,
    pub right_to_left: bool,
    /// Words in the opening screen's title.
    pub words: usize,
}

pub(super) struct Stage {
    pub step: OnboardingStep,
    serial: u32,
    pub panel: Option<Panel>,
    /// The step before, on its way out as one piece.
    pub leaving: Option<(Panel, Part)>,
    pub first: Option<FirstScreen>,
    /// Opacity of the card's background, header and actions.
    pub surface: Tween,
    /// Opacity of the cover over the real window.
    pub veil: Tween,
    veiled: bool,
}

impl Stage {
    /// Setup's first screen. Only the opening screen plays; a later step is
    /// simply there.
    pub(super) fn open(turn: &Turn, clock: Clock) -> Self {
        let opening = turn.step == OnboardingStep::Ignition;
        let on = f32::from(u8::from(opening));
        Self {
            step: turn.step,
            serial: turn.serial,
            panel: (!opening).then(|| Panel::resting(turn.step)),
            leaving: None,
            first: opening.then(|| FirstScreen::play(turn.words, clock)),
            surface: Tween::rest(1.0 - on, clock.now),
            veil: Tween::rest(on, clock.now),
            veiled: opening,
        }
    }

    pub(super) const fn serial(&self) -> u32 {
        self.serial
    }

    pub(super) const fn is_current(&self, turn: &Turn) -> bool {
        self.serial == turn.serial
    }

    /// Covers the window while its real layout changes behind the outline.
    pub(super) fn follow_veil(
        &mut self,
        step: OnboardingStep,
        chrome_veiled: bool,
        fade_ms: f32,
        clock: Clock,
    ) {
        let opening = OnboardingStep::Ignition;
        if step != opening && self.step != opening && chrome_veiled != self.veiled {
            self.set_veil(chrome_veiled, fade_ms, 0.0, clock);
        }
    }

    fn set_veil(&mut self, on: bool, ms: f32, delay_ms: f32, clock: Clock) {
        self.veiled = on;
        self.veil.retarget(
            f32::from(u8::from(on)),
            ms,
            delay_ms,
            curves::ONBOARDING_EASE_OUT,
            clock,
        );
    }

    fn set_surface(&mut self, on: bool, delay_ms: f32, clock: Clock) {
        self.surface.retarget(
            f32::from(u8::from(on)),
            ONBOARDING.card_fade_ms,
            delay_ms,
            curves::ONBOARDING_EASE_OUT,
            clock,
        );
    }

    /// Moves on to another step.
    pub(super) fn turn(&mut self, turn: &Turn, clock: Clock) {
        let opening = OnboardingStep::Ignition;
        let from = self.step;
        self.step = turn.step;
        self.serial = turn.serial;
        if from == turn.step {
            return;
        }
        let forward = (turn.direction == OnboardingDirection::Forward) != turn.right_to_left;
        let direction = if forward { 1.0 } else { -1.0 };
        let mut delay = 0.0;
        if let Some(panel) = self.panel.take() {
            let recede = Recede {
                ms: ONBOARDING.recede_ms,
                delay_ms: 0.0,
                curve: curves::ONBOARDING_EASE_IN,
                to: (-f32::from(ONBOARDING.recede_shift) * direction, 0.0),
            };
            self.leaving = clock
                .animate
                .then(|| (panel, Part::Rest.leave(recede, clock)));
        }
        if from == opening
            && let Some(first) = &mut self.first
        {
            delay = if clock.animate {
                first.leave(clock)
            } else {
                0.0
            };
        }
        if turn.step == opening {
            self.first = Some(FirstScreen::play(turn.words, clock));
            self.set_veil(true, ONBOARDING.card_fade_ms, 0.0, clock);
            self.set_surface(false, 0.0, clock);
            return;
        }
        if from == opening {
            self.set_veil(false, ONBOARDING.card_fade_ms, delay, clock);
            self.set_surface(true, delay, clock);
        }
        let shift = f32::from(ONBOARDING.rise_shift) * direction;
        self.panel = Some(Panel::rising(turn.step, shift, delay, clock));
    }

    /// Advances every part and drops the screens that are gone.
    pub(super) fn step(&mut self, now: Instant) -> bool {
        let opening = self.step == OnboardingStep::Ignition;
        let fading = self.surface.moving(now);
        let mut moving = fading || self.veil.moving(now);
        if let Some((_, part)) = &mut self.leaving {
            let leaving = part.step(now);
            moving |= leaving;
            // The card keeps its size until it has faded.
            let held = opening && fading;
            if !leaving && !held {
                self.leaving = None;
            }
        }
        if let Some(panel) = &mut self.panel {
            for part in panel.parts() {
                moving |= part.step(now);
            }
        }
        if let Some(first) = &mut self.first {
            let playing = first.step(now);
            moving |= playing;
            if !opening && !playing && !self.veil.moving(now) {
                self.first = None;
            }
        }
        moving
    }
}

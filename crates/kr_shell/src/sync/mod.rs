//! Sync, as a page of Settings and as a step of first-run setup.
//!
//! The browser reports the state, and `kr_core` has the rules for it. This view
//! draws both places from that. It keeps only what the user is in the middle
//! of: the recovery key they type and the question they still have to answer.

mod devices;
mod parts;
mod recovery_key;
mod setup;
mod status;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, SharedString, Subscription, WeakEntity,
    Window, div,
};
use kr_core::{
    model::{
        onboarding::OnboardingStep,
        settings::SettingsSection,
        sync::{SyncAction, SyncItem, SyncState},
    },
    state::store::Store,
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, TextInput, TextInputPolicy, focus_stop::request_focus};

use crate::{ShellSession, calendar::prepare_library_calendar, settings::style::SettingsStyle};
use parts::Page;

const CANCEL_ID: &str = "sync-cancel";
const FOLDER_ID: &str = "sync-folder-button";
const COPY_KEY_ID: &str = "sync-key-copy";
const NEW_KEY_ID: &str = "sync-key-new";
const TURN_OFF_ID: &str = "sync-turn-off";

/// Takes the keyboard when the control that had it went away.
type KeyboardFallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Where the panel is.
pub(crate) enum Place {
    Settings,
    /// Setup has only what turning sync on takes. The rest is in Settings.
    Setup(KeyboardFallback),
}

/// A question that stands in for the row it belongs to until it's answered.
#[derive(Clone, PartialEq, Eq)]
enum Question {
    TurnOff,
    /// The device's id.
    RemoveDevice(String),
    ReplaceKey,
}

impl Question {
    /// Whether there is still something to ask.
    fn applies(&self, state: &SyncState) -> bool {
        match self {
            Self::TurnOff => state.set_up(),
            Self::RemoveDevice(id) => {
                state.manageable()
                    && state
                        .devices
                        .iter()
                        .any(|device| device.id == *id && !device.this_device)
            }
            Self::ReplaceKey => state.manageable() && state.recovery_key.is_none(),
        }
    }

    /// The button that asks it.
    fn button(&self) -> SharedString {
        match self {
            Self::TurnOff => TURN_OFF_ID.into(),
            Self::RemoveDevice(id) => remove_id(id),
            Self::ReplaceKey => NEW_KEY_ID.into(),
        }
    }
}

fn remove_id(device: &str) -> SharedString {
    format!("sync-remove-{device}").into()
}

/// Which controls the panel shows. A change can take the focused one away.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    set_up: bool,
    joins: bool,
    shows_key: bool,
}

pub(crate) struct SyncPanel {
    session: WeakEntity<ShellSession>,
    place: Place,
    root: FocusHandle,
    /// The recovery key the user types to join existing data.
    key: Entity<TextInput>,
    question: Option<Question>,
    /// The recovery key on screen was copied.
    copied: bool,
    shape: Option<Shape>,
    _changes: Option<Subscription>,
}

impl SyncPanel {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Self {
        let signal = session.upgrade().map(|session| {
            let session = session.read(cx);
            match place {
                Place::Settings => session.settings_signal(),
                Place::Setup(_) => session.onboarding_signal(),
            }
        });
        let changes = signal.map(|signal| cx.observe(&signal, |panel, _, cx| panel.follow(cx)));
        if matches!(place, Place::Settings) {
            // The time of the last sync uses the user's own date format.
            prepare_library_calendar(cx);
        }
        let panel = cx.weak_entity();
        let key = cx.new(|cx| {
            let mut input = TextInput::new("sync-key-input", "", cx);
            input.set_label_provider(|| t!("sync-recovery-key"), cx);
            // Nothing may learn, correct or send off what is typed here.
            input.set_policy(
                TextInputPolicy {
                    spell_check: false,
                    text_prediction: false,
                    ..TextInputPolicy::default()
                },
                cx,
            );
            drop(input.focus_handle(cx).tab_stop(true));
            let typed = panel.clone();
            input.on_change(move |_, _, cx| {
                let panel = typed.clone();
                cx.defer(move |cx| drop(panel.update(cx, |_, cx| cx.notify())));
            });
            input.on_submit(move |_, _, cx| {
                let panel = panel.clone();
                cx.defer(move |cx| drop(panel.update(cx, |panel, cx| panel.turn_on(cx))));
            });
            input
        });
        Self {
            session,
            place,
            root: cx.focus_handle(),
            key,
            question: None,
            copied: false,
            shape: None,
            _changes: changes,
        }
    }

    /// Whether the key field has the keyboard.
    pub(crate) fn typing(&self, window: &Window, cx: &App) -> bool {
        self.key.focus_handle(cx).is_focused(window)
    }

    /// Takes back an open question. Returns whether there was one.
    pub(crate) fn close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(question) = self.question.take() else {
            return false;
        };
        if window.last_input_was_keyboard() {
            request_focus(question.button(), window, cx);
        }
        cx.notify();
        true
    }

    fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.question = Some(question);
        if window.last_input_was_keyboard() {
            // The safe answer is the default one.
            request_focus(CANCEL_ID, window, cx);
        }
        cx.notify();
    }

    fn answer(&mut self, action: SyncAction, window: &mut Window, cx: &mut Context<Self>) {
        self.close_question(window, cx);
        self.act(action, cx);
    }

    /// Whether this place shows sync now.
    fn shown(&self, store: &Store) -> bool {
        match self.place {
            Place::Settings => {
                let settings = store.settings();
                settings.open && settings.section == SettingsSection::Sync
            }
            Place::Setup(_) => {
                let setup = store.onboarding();
                setup.open && setup.step == OnboardingStep::Sync
            }
        }
    }

    /// Drops what the newest state has no more use for. A typed key goes as
    /// soon as it did its work, or the user went elsewhere.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let (wants_key, shows_key, asks) = {
            let store = session.read(cx).store();
            let state = store.sync().filter(|_| self.shown(store));
            (
                state.is_some_and(|state| !state.set_up() && state.joins()),
                state.is_some_and(|state| state.recovery_key.is_some()),
                state
                    .zip(self.question.as_ref())
                    .is_some_and(|(state, question)| question.applies(state)),
            )
        };
        if !wants_key {
            self.key.update(cx, |input, cx| input.set_value("", cx));
        }
        self.copied &= shows_key;
        if !asks {
            self.question = None;
        }
        cx.notify();
    }

    fn act(&self, action: SyncAction, cx: &mut Context<Self>) {
        drop(
            self.session
                .update(cx, |session, cx| session.sync_action(action, cx)),
        );
    }

    /// Asks the browser for what `request` makes of the newest state.
    fn act_on(
        &self,
        request: impl FnOnce(&SyncState) -> Option<SyncAction>,
        cx: &mut Context<Self>,
    ) {
        let action = self
            .session
            .upgrade()
            .and_then(|session| session.read(cx).store().sync().and_then(request));
        if let Some(action) = action {
            self.act(action, cx);
        }
    }

    fn turn_on(&self, cx: &mut Context<Self>) {
        let typed = self.key.read(cx).value().to_owned();
        self.act_on(|state| state.turn_on(&typed), cx);
    }

    fn set_item(&self, item: SyncItem, on: bool, cx: &mut Context<Self>) {
        self.act_on(|state| Some(state.with_item(item, on)), cx);
    }

    /// Keeps the keyboard in use when the state took the focused control away.
    fn keep_focus(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self
            .shape
            .replace(shape)
            .is_some_and(|before| before != shape);
        if !changed || !self.root.contains_focused(window, cx) {
            return;
        }
        let next = if shape.shows_key {
            COPY_KEY_ID
        } else if !shape.set_up {
            FOLDER_ID
        } else if let Place::Setup(fallback) = &self.place {
            let fallback = Rc::clone(fallback);
            window.defer(cx, move |window, cx| fallback(window, cx));
            return;
        } else {
            // The other buttons can be off right after a change.
            TURN_OFF_ID
        };
        request_focus(next, window, cx);
    }
}

impl Render for SyncPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(cx.theme().sizes.settings.section_gap);
        let Some(session) = self.session.upgrade() else {
            return root;
        };
        let shape = session.read(cx).store().sync().map(|state| Shape {
            set_up: state.set_up(),
            joins: state.joins(),
            shows_key: state.recovery_key.is_some(),
        });
        if let Some(shape) = shape {
            self.keep_focus(shape, window, cx);
        }
        // Nothing to draw before the browser's first report.
        let page = session.read(cx).store().sync().map(|state| Page {
            panel: self,
            state,
            style: SettingsStyle::resolve(cx),
            cx,
        });
        let sections = page.map_or_else(Vec::new, |page| page.sections());
        root.track_focus(&self.root)
            // In setup, a press beside the controls leaves focus where it is.
            .when(matches!(self.place, Place::Setup(_)), |root| {
                root.on_any_mouse_down(|_, window, _| window.prevent_default())
            })
            .children(sections)
    }
}

//! Embed compact-reveal hover driver and one-shot timer management
//! (`shell_view.cpp:2987-3021, 3089-3164, 3388-3566`, `shell.cpp:854-924`).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui::{App, AsyncApp, Entity, Task};
use kr_core::{
    core::geometry::Point,
    layout::reveal_hover::{
        HorizontalLeave, RevealHoverInput, RevealHoverTracker, RevealRetractAction,
        RevealRetractState, is_outside_nearby, native_caption_bands,
    },
    model::{
        appearance_controls::ReduceMotion,
        layout::{TabLayout, ToolbarLayout},
    },
};
use kr_shell::ShellSession;

use crate::{
    input::InputState,
    platform::{self, NativeWindow},
    reentrancy,
    registry::ShellId,
    shell::{SHELLS, Shell},
    snapshot::ShellSnapshot,
};

/// The keep-open bits of a mouse press: its button, and the capture it takes.
const KEEP_OPEN_PRESS: u16 = 1 << 8 | 1 << 10;

/// Which one-shot timers ran out since the last evaluation.
#[derive(Clone, Copy, Default)]
pub(super) struct Elapsed {
    pub(super) caption: bool,
    pub(super) outside: bool,
    pub(super) horizontal: HorizontalLeave,
}

/// What one evaluation read from Windows and the session.
struct Reading {
    hover: RevealHoverInput,
    /// Why the reveals stay open, one bit per reason.
    keep_open: u16,
    owns_pointer: bool,
    sidebar: bool,
    toolbar: bool,
    /// Whether the toolbar hides without waiting for the next turn.
    immediate_toolbar: bool,
    /// The top left corner of the client area on the screen.
    #[cfg(windows)]
    origin: platform::input::NativePoint,
    /// Whether a drag, a hover card or a closing tab follows the pointer.
    #[cfg(windows)]
    followed: bool,
}

/// Owns the per-shell hover-evaluation state, delayed-retract serials, and
/// replacement one-shot GPUI timers for compact sidebar and toolbar reveals.
#[derive(Default)]
pub(super) struct RevealController {
    tracker: RefCell<RevealHoverTracker>,
    retract: RefCell<RevealRetractState>,
    last_interaction: Cell<u64>,
    outside_timer: RefCell<Option<Task<()>>>,
    caption_timer: RefCell<Option<Task<()>>>,
    horizontal_timer: RefCell<Option<Task<()>>>,
    sidebar_retract_timer: RefCell<Option<Task<()>>>,
    toolbar_retract_timer: RefCell<Option<Task<()>>>,
    last_trace: Cell<Option<(u16, bool, bool)>>,
}

impl RevealController {
    /// Cancels all outstanding reveal timers and resets pending hover state.
    pub(super) fn cancel_all(&self) {
        self.tracker.borrow_mut().reset();
        self.retract.borrow_mut().reset();
        *self.outside_timer.borrow_mut() = None;
        *self.caption_timer.borrow_mut() = None;
        *self.horizontal_timer.borrow_mut() = None;
        *self.sidebar_retract_timer.borrow_mut() = None;
        *self.toolbar_retract_timer.borrow_mut() = None;
    }

    /// Drops pending caption and horizontal leave work when a native move,
    /// size or system-menu loop starts or ends (`shell_view.cpp:354-381`).
    pub(super) fn cancel_for_frame_loop(&self) {
        if let Ok(mut tracker) = self.tracker.try_borrow_mut() {
            tracker.cancel_for_frame_loop();
        }
    }

    /// Invalidates any pending sidebar retract timer after a layout update.
    pub(super) fn bump_sidebar_serial(&self) {
        self.retract.borrow_mut().bump_sidebar_serial();
        *self.sidebar_retract_timer.borrow_mut() = None;
    }

    /// Reads the pointer, the windows and the session for one evaluation.
    /// Returns `None` when the platform can't place the pointer in the frame.
    fn read(
        frame: NativeWindow,
        input: &InputState,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        native_caption_visible: bool,
        elapsed: Elapsed,
        cx: &App,
    ) -> Option<Reading> {
        let screen = platform::cursor_position()?;
        let owns_pointer = input.owns_window(platform::window_at(screen));
        let cursor = platform::screen_to_client(frame, screen)?;
        let foreground_owned = input.owns_window(platform::foreground_window());
        let zoomed = platform::window_zoomed(frame);
        let capture = platform::capture_window();
        let capture_owned = !platform::window_invalid(capture) && input.owns_window(capture);

        let snap = snapshot.borrow();
        let guard = session.read(cx);
        let store = guard.store();
        let scale = if snap.window.scale_factor.is_finite() && snap.window.scale_factor > 0.0 {
            snap.window.scale_factor
        } else {
            1.0
        };
        let url_drag = snap.url_drag_active;
        let point = if url_drag {
            snap.url_drag_point
        } else {
            Point {
                x: cursor.x as f32 / scale,
                y: cursor.y as f32 / scale,
            }
        };
        let layout = guard.layout();
        let animations_enabled = !store.window().theme.high_contrast
            && match store.settings().appearance().customization.reduce_motion {
                ReduceMotion::Never => true,
                ReduceMotion::Always => false,
                ReduceMotion::System => !cx.reduce_motion(),
            };
        // One bit per term, so a debug trace can name what holds a reveal.
        let keep_open = [
            input.in_size_move(),
            input.in_sdk_move_size(),
            input.in_menu_loop(),
            store.menu().is_some(),
            store.command_bar().open,
            store.tab_switcher().open,
            store.permissions().prompt().is_some(),
            input.has_visible_grabbing_popup(),
            input.pointer_down(),
            input.composing(),
            capture_owned,
            input.download_drag_active(),
            // Open, or held half-way in by a swipe that needs the sidebar.
            guard.library_shown(),
            store.inbox().open().is_some(),
            input.keyboard_holds_chrome(),
            // Its popup hangs from a control in the chrome. The browser clears
            // the action's flag once the popup closes.
            snap.extension_popup.is_some(),
        ]
        .into_iter()
        .enumerate()
        .fold(0u16, |mask, (bit, on)| mask | (u16::from(on) << bit));
        let hover = RevealHoverInput {
            point,
            owns_pointer: owns_pointer || url_drag,
            outside_nearby: is_outside_nearby(snap.window.client, point, foreground_owned),
            foreground_owned,
            zoomed,
            animations_enabled,
            horizontal_deactivated: false,
            keep_open: keep_open != 0,
            space_creation_owns_input: store.workspace_editor().sidebar_creation.is_some(),
            native_caption_visible,
            single: layout.toolbar_layout == ToolbarLayout::Single,
            sidebar_on_right: layout.sidebar_on_right,
            sidebar_visibility_overridden: layout.sidebar_visibility_overridden,
            vertical_top_toolbar: layout.vertical_top_toolbar(),
            horizontal_compact: layout.horizontal_compact(),
            sidebar_overlays: layout.sidebar_overlays,
            toolbar_overlays: layout.toolbar_overlays,
            sidebar_visible: layout.sidebar_visible,
            toolbar_visible: layout.toolbar_visible,
            caption_visible: layout.caption_visible,
            caption_overlay: layout.caption_overlay,
            client: snap.window.client,
            sidebar: layout.sidebar,
            toolbar: layout.toolbar,
            caption_reveal: layout.caption_reveal,
            toolbar_hover: layout.toolbar_hover,
            sidebar_hover: layout.sidebar_hover,
            toolbar_island: layout.toolbar_island,
            caption_bands: native_caption_bands(snap.window.client, layout.native_titlebar),
            caption_delay_elapsed: elapsed.caption,
            outside_deadline_elapsed: elapsed.outside,
            horizontal_elapsed: elapsed.horizontal,
        };
        Some(Reading {
            hover,
            keep_open,
            owns_pointer,
            sidebar: store.window().sidebar_revealed,
            toolbar: store.window().toolbar_revealed,
            immediate_toolbar: layout.single_frameless
                || !matches!(layout.tabs, TabLayout::Vertical),
            #[cfg(windows)]
            origin: platform::input::NativePoint {
                x: screen.x - cursor.x,
                y: screen.y - cursor.y,
            },
            #[cfg(windows)]
            followed: url_drag || guard.pointer_followed(cx),
        })
    }

    /// Hides the compact sidebar with the Library that covers it, unless the
    /// pointer is on it or something else uses it. Runs while the panel still
    /// covers the sidebar, so it is never seen on its way out.
    pub(super) fn library_closed(
        &self,
        frame: NativeWindow,
        input: &InputState,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        native_caption_visible: bool,
        cx: &mut App,
    ) {
        {
            let snap = snapshot.borrow();
            if !snap.presented || snap.editor_open || snap.modal_open {
                return;
            }
        }
        let Some(mut reading) = Self::read(
            frame,
            input,
            session,
            snapshot,
            native_caption_visible,
            Elapsed::default(),
            cx,
        ) else {
            return;
        };
        reading.hover.keep_open = reading.keep_open & !KEEP_OPEN_PRESS != 0;
        if !self.tracker.borrow_mut().library_closed(&reading.hover) {
            return;
        }
        self.bump_sidebar_serial();
        session.update(cx, |s, cx| {
            s.set_reveal_targets(false, reading.toolbar, cx);
        });
    }

    /// Evaluates pointer position and keep-open state inside `App` outside any
    /// entity lease, then schedules one-shot timers or applies reveal targets.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors RefreshReveals' three timer-elapsed flags and shell handles"
    )]
    pub(super) fn refresh(
        &self,
        id: ShellId,
        frame: NativeWindow,
        input: &InputState,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        native_caption_visible: bool,
        elapsed: Elapsed,
        cx: &mut App,
    ) {
        if !snapshot.borrow().presented {
            self.cancel_all();
            return;
        }
        self.sync_interaction(input);
        if self.rests_on_chrome(frame, session, snapshot, elapsed, cx) {
            #[cfg(windows)]
            input.pointer_rest.set(None);
            return;
        }

        let Some(reading) = Self::read(
            frame,
            input,
            session,
            snapshot,
            native_caption_visible,
            elapsed,
            cx,
        ) else {
            return;
        };
        let hover_input = reading.hover;
        let (cur_sidebar, cur_toolbar) = (reading.sidebar, reading.toolbar);

        ShellSession::refresh_tab_preview_pointer(
            session,
            hover_input.point,
            reading.owns_pointer,
            cx,
        );

        let (decision, saved_interaction) = {
            let mut tracker = self.tracker.borrow_mut();
            let decision = tracker.evaluate(&hover_input);
            (decision, tracker.interaction())
        };

        if let Some(timer) = decision.schedule_outside {
            let task = spawn_reveal_timer(id, timer.delay_ms, cx, move |live, cx| {
                live.on_outside_reveal_timer(timer.serial, cx);
            });
            *self.outside_timer.borrow_mut() = Some(task);
        }
        if let Some(timer) = decision.schedule_caption {
            let task = spawn_reveal_timer(id, timer.delay_ms, cx, move |live, cx| {
                live.on_caption_reveal_timer(timer.serial, cx);
            });
            *self.caption_timer.borrow_mut() = Some(task);
        }
        if let Some(timer) = decision.schedule_horizontal {
            let task = spawn_reveal_timer(id, timer.delay_ms, cx, move |live, cx| {
                live.on_horizontal_reveal_timer(timer.serial, saved_interaction, timer.leave, cx);
            });
            *self.horizontal_timer.borrow_mut() = Some(task);
        }

        if decision.hold_outside_early_return {
            return;
        }

        let mut next_sidebar = cur_sidebar;
        let mut next_toolbar = cur_toolbar;

        if let Some(reveal) = decision.sidebar_reveal {
            let locked =
                hover_input.sidebar_visibility_overridden || hover_input.space_creation_owns_input;
            let action =
                self.retract
                    .borrow_mut()
                    .on_sidebar_reveal_changed(locked, cur_sidebar, reveal);
            match action {
                RevealRetractAction::None => {
                    *self.sidebar_retract_timer.borrow_mut() = None;
                }
                RevealRetractAction::ApplyNow(value) => {
                    *self.sidebar_retract_timer.borrow_mut() = None;
                    next_sidebar = value;
                }
                RevealRetractAction::ScheduleDelay { serial, delay_ms } => {
                    let task = spawn_reveal_timer(id, delay_ms, cx, move |live, cx| {
                        live.on_sidebar_retract_timer(serial, cx);
                    });
                    *self.sidebar_retract_timer.borrow_mut() = Some(task);
                }
                RevealRetractAction::DeferZero { .. } => {}
            }
        }

        if let Some(reveal) = decision.toolbar_reveal {
            let action = self.retract.borrow_mut().on_toolbar_reveal_changed(
                reading.immediate_toolbar,
                cur_toolbar,
                reveal,
            );
            match action {
                RevealRetractAction::None => {
                    *self.toolbar_retract_timer.borrow_mut() = None;
                }
                RevealRetractAction::ApplyNow(value) => {
                    *self.toolbar_retract_timer.borrow_mut() = None;
                    next_toolbar = value;
                }
                RevealRetractAction::DeferZero { serial } => {
                    let task = spawn_zero_defer(id, cx, move |live, cx| {
                        live.on_toolbar_retract_timer(serial, cx);
                    });
                    *self.toolbar_retract_timer.borrow_mut() = Some(task);
                }
                RevealRetractAction::ScheduleDelay { .. } => {}
            }
        }

        self.trace(&hover_input, reading.keep_open, cur_toolbar, next_toolbar);

        #[cfg(windows)]
        {
            let revealed = cur_sidebar || cur_toolbar || next_sidebar || next_toolbar;
            let rest = if reading.followed || revealed {
                None
            } else {
                self.rest(&reading, snapshot)
            };
            input.pointer_rest.set(rest);
        }

        if (next_sidebar, next_toolbar) != (cur_sidebar, cur_toolbar) {
            session.update(cx, |s, cx| {
                s.set_reveal_targets(next_sidebar, next_toolbar, cx);
            });
        }
    }

    /// Whether the pointer is over docked chrome with nothing to reveal, hide or
    /// follow. Finding the window under it is the costly part of a look, and
    /// here no answer changes anything.
    ///
    /// A pointer over the page takes the full look, which lets the moves after
    /// it pass ([`Self::rest`]).
    fn rests_on_chrome(
        &self,
        frame: NativeWindow,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        elapsed: Elapsed,
        cx: &App,
    ) -> bool {
        let timed =
            elapsed.caption || elapsed.outside || elapsed.horizontal != HorizontalLeave::None;
        // The trace names what holds a reveal, which takes the full look.
        if timed || log::log_enabled!(log::Level::Debug) {
            return false;
        }
        let snap = snapshot.borrow();
        let session = session.read(cx);
        let layout = session.layout();
        if snap.url_drag_active
            || !self.tracker.borrow().settled(&layout)
            || session.pointer_followed(cx)
        {
            return false;
        }
        let scale = snap.window.scale_factor;
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        platform::cursor_position()
            .and_then(|screen| platform::screen_to_client(frame, screen))
            .is_some_and(|cursor| {
                let point = Point {
                    x: cursor.x as f32 / scale,
                    y: cursor.y as f32 / scale,
                };
                layout.sidebar.contains(point) || layout.toolbar.contains(point)
            })
    }

    /// Where the pointer can go before a reveal has to look at it again.
    #[cfg(windows)]
    fn rest(
        &self,
        reading: &Reading,
        snapshot: &RefCell<ShellSnapshot>,
    ) -> Option<crate::input::pointer_rest::PointerRest> {
        let areas = self.tracker.borrow().resting(&reading.hover)?;
        let scale = snapshot.borrow().window.scale_factor;
        Some(crate::input::pointer_rest::PointerRest {
            origin: reading.origin,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            client: reading.hover.client,
            areas,
            found: std::time::Instant::now(),
        })
    }

    /// With `KR_UI_LOG=debug`, records what holds the toolbar reveal whenever
    /// the keep-open terms or the toolbar target change, never per move.
    /// Bits: size/move, SDK move, menu loop, menu, command bar, tab switcher,
    /// permission prompt, popup, chrome press, IME, capture, download drag,
    /// Library, inbox, keyboard in the chrome, extension popup.
    fn trace(&self, input: &RevealHoverInput, keep_open: u16, current: bool, next: bool) {
        if !log::log_enabled!(log::Level::Debug) {
            return;
        }
        let state = (keep_open, current, next);
        if self.last_trace.replace(Some(state)) == Some(state) {
            return;
        }
        log::debug!(
            "reveal: keep_open={keep_open:#06x} toolbar {current}->{next} caption_visible={} \
             native_caption={} owns_pointer={} point=({:.0},{:.0})",
            input.caption_visible,
            input.native_caption_visible,
            input.owns_pointer,
            input.point.x,
            input.point.y,
        );
    }

    pub(super) fn finish_outside_timer(&self, serial: u64, input: &InputState) -> bool {
        self.sync_interaction(input);
        self.tracker.borrow_mut().finish_outside_timer(serial)
    }

    pub(super) fn finish_caption_timer(&self, serial: u64, input: &InputState) -> bool {
        self.sync_interaction(input);
        self.tracker.borrow_mut().finish_caption_timer(serial)
    }

    pub(super) fn finish_horizontal_timer(
        &self,
        serial: u64,
        saved_interaction: u64,
        leave: HorizontalLeave,
        input: &InputState,
    ) -> Option<HorizontalLeave> {
        self.sync_interaction(input);
        self.tracker
            .borrow_mut()
            .finish_horizontal_timer(serial, saved_interaction, leave)
    }

    pub(super) fn complete_sidebar_retract(
        &self,
        serial: u64,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        cx: &mut App,
    ) {
        if !snapshot.borrow().presented {
            return;
        }
        let (cur_sidebar, cur_toolbar) = {
            let store = session.read(cx).store();
            (
                store.window().sidebar_revealed,
                store.window().toolbar_revealed,
            )
        };
        if self
            .retract
            .borrow()
            .complete_sidebar_hide(serial, cur_sidebar)
        {
            session.update(cx, |s, cx| s.set_reveal_targets(false, cur_toolbar, cx));
        }
    }

    pub(super) fn complete_toolbar_retract(
        &self,
        serial: u64,
        session: &Entity<ShellSession>,
        snapshot: &RefCell<ShellSnapshot>,
        cx: &mut App,
    ) {
        if !snapshot.borrow().presented {
            return;
        }
        let (cur_sidebar, cur_toolbar) = {
            let store = session.read(cx).store();
            (
                store.window().sidebar_revealed,
                store.window().toolbar_revealed,
            )
        };
        if self
            .retract
            .borrow()
            .complete_toolbar_hide(serial, cur_toolbar)
        {
            session.update(cx, |s, cx| s.set_reveal_targets(cur_sidebar, false, cx));
        }
    }

    fn sync_interaction(&self, input: &InputState) {
        let current = input.interaction();
        if self.last_interaction.replace(current) != current {
            self.tracker.borrow_mut().note_interaction();
        }
    }
}

fn spawn_reveal_timer(
    id: ShellId,
    delay_ms: u64,
    cx: &App,
    on_fire: impl FnOnce(&Shell, &mut App) + 'static,
) -> Task<()> {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(delay_ms))
            .await;
        let Some(app) =
            SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
        else {
            return;
        };
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            if let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) {
                on_fire(&shell, cx);
            }
        });
    })
}

fn spawn_zero_defer(
    id: ShellId,
    cx: &App,
    on_fire: impl FnOnce(&Shell, &mut App) + 'static,
) -> Task<()> {
    cx.spawn(async move |_: &mut AsyncApp| {
        let Some(app) =
            SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
        else {
            return;
        };
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            if let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) {
                on_fire(&shell, cx);
            }
        });
    })
}

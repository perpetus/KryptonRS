//! Pure compact-reveal pointer evaluation and delayed-retract state machines
//! (`shell_view.cpp:3081-3164, 3388-3566, 3625-3632`; `shell.cpp:854-924`).

use crate::{
    core::geometry::{Point, Rect},
    layout::shell_layout::ShellLayout,
    metrics::compact,
    model::window::{CaptionSource, NativeTitleBarMetrics},
};

/// Horizontal compact pointer leave zone (`HorizontalLeave`, `shell_view.cpp:3081`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalLeave {
    #[default]
    None,
    Inside,
    Outside,
}

/// One-shot timer request emitted by [`RevealHoverTracker::evaluate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevealTimer {
    pub serial: u64,
    pub delay_ms: u64,
}

/// One-shot horizontal compact leave timer (`shell_view.cpp:3146-3163`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HorizontalLeaveTimer {
    pub serial: u64,
    pub leave: HorizontalLeave,
    pub delay_ms: u64,
}

/// Inputs for one pointer hover reveal evaluation (`shell_view.cpp:3388-3566`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealHoverInput {
    pub point: Point,
    pub owns_pointer: bool,
    pub outside_nearby: bool,
    pub foreground_owned: bool,
    pub zoomed: bool,
    pub animations_enabled: bool,
    pub horizontal_deactivated: bool,
    pub keep_open: bool,
    pub space_creation_owns_input: bool,
    pub native_caption_visible: bool,
    pub single: bool,
    pub sidebar_on_right: bool,
    pub sidebar_visibility_overridden: bool,
    pub vertical_top_toolbar: bool,
    pub horizontal_compact: bool,
    pub sidebar_overlays: bool,
    pub toolbar_overlays: bool,
    pub sidebar_visible: bool,
    pub toolbar_visible: bool,
    pub caption_visible: bool,
    pub caption_overlay: bool,
    pub client: Rect,
    pub sidebar: Rect,
    pub toolbar: Rect,
    pub caption_reveal: Rect,
    pub toolbar_hover: Rect,
    pub sidebar_hover: Rect,
    pub toolbar_island: Rect,
    pub caption_bands: [Rect; 2],
    pub caption_delay_elapsed: bool,
    pub outside_deadline_elapsed: bool,
    pub horizontal_elapsed: HorizontalLeave,
}

/// Output actions from evaluating [`RevealHoverInput`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RevealHoverDecision {
    pub sidebar_reveal: Option<bool>,
    pub toolbar_reveal: Option<bool>,
    pub sidebar_yielded: bool,
    pub hold_outside_early_return: bool,
    pub schedule_outside: Option<RevealTimer>,
    pub schedule_caption: Option<RevealTimer>,
    pub schedule_horizontal: Option<HorizontalLeaveTimer>,
}

/// Computes the left and right native caption exclusion bands (`NativeCaptionBands`,
/// `shell_view.cpp:3625-3632`).
#[must_use]
pub fn native_caption_bands(client: Rect, native_titlebar: NativeTitleBarMetrics) -> [Rect; 2] {
    if native_titlebar.source == CaptionSource::Interface {
        return [Rect::default(); 2];
    }
    let height = native_titlebar.height.clamp(0.0, client.height);
    let left = native_titlebar.left_inset.clamp(0.0, client.width);
    let right = native_titlebar.right_inset.clamp(0.0, client.width);
    [
        Rect {
            x: client.x,
            y: client.y,
            width: left,
            height,
        },
        Rect {
            x: client.right() - right,
            y: client.y,
            width: right,
            height,
        },
    ]
}

/// Returns whether a pointer outside `client` still sits inside the near-window
/// hold band (`shell_view.cpp:3409-3415`).
#[must_use]
pub fn is_outside_nearby(client: Rect, point: Point, foreground_owned: bool) -> bool {
    let outside = !client.contains(point);
    outside
        && foreground_owned
        && client
            .inset_edges(
                -compact::OUTSIDE_HORIZONTAL,
                -compact::OUTSIDE_VERTICAL,
                -compact::OUTSIDE_HORIZONTAL,
                -compact::OUTSIDE_VERTICAL,
            )
            .contains(point)
}

/// Stateful pointer-hover reveal evaluator matching `shell_view.cpp`'s
/// `RefreshReveals` and `RefreshHorizontalReveal` serial/pending state.
#[derive(Clone, Debug, Default)]
pub struct RevealHoverTracker {
    sidebar_hovered: bool,
    toolbar_hovered: bool,
    outside_hover_pending: bool,
    outside_hover_expired: bool,
    outside_hover_serial: u64,
    caption_hover_pending: bool,
    caption_hover_serial: u64,
    horizontal_leave: HorizontalLeave,
    horizontal_hide_serial: u64,
    input_interaction: u64,
}

impl RevealHoverTracker {
    /// Increments the interaction counter on pointer or keyboard activity
    /// (`input_interaction_`, `shell_view.cpp:3147-3159`).
    pub const fn note_interaction(&mut self) {
        self.input_interaction = self.input_interaction.wrapping_add(1);
    }

    /// Captures the current interaction generation when scheduling a horizontal timer.
    #[must_use]
    pub const fn interaction(&self) -> u64 {
        self.input_interaction
    }

    /// Whether nothing waits on the pointer and `layout` has nothing to reveal
    /// or hide, so [`Self::evaluate`] answers the same wherever it is.
    #[must_use]
    pub fn settled(&self, layout: &ShellLayout) -> bool {
        let waiting = self.sidebar_hovered
            || self.toolbar_hovered
            || self.outside_hover_pending
            || self.outside_hover_expired
            || self.caption_hover_pending
            || self.horizontal_leave != HorizontalLeave::None;
        let sidebar_revealable = !layout.sidebar_visibility_overridden
            && !layout.sidebar.is_empty()
            && (!layout.sidebar_visible || layout.sidebar_overlays);
        let toolbar_revealable =
            !layout.toolbar.is_empty() && (!layout.toolbar_visible || layout.toolbar_overlays);
        !(waiting
            || sidebar_revealable
            || toolbar_revealable
            || layout.horizontal_compact()
            || layout.caption_visible
            || layout.caption_overlay)
            && layout.caption_reveal.is_empty()
    }

    /// Evaluates one hover refresh pass (`RefreshReveals`, `shell_view.cpp:3418-3566`).
    #[must_use]
    pub fn evaluate(&mut self, input: &RevealHoverInput) -> RevealHoverDecision {
        let point = pointer_in_client(input);
        if input.horizontal_compact {
            return self.evaluate_horizontal(input, point);
        }

        let mut decision = RevealHoverDecision::default();
        let sidebar_revealable = !input.sidebar_visibility_overridden
            && !input.sidebar.is_empty()
            && (!input.sidebar_visible || input.sidebar_overlays);
        let toolbar_revealable =
            !input.toolbar.is_empty() && (!input.toolbar_visible || input.toolbar_overlays);
        let hold_outside = !input.owns_pointer
            && input.outside_nearby
            && (input.caption_visible
                || (toolbar_revealable && input.toolbar_visible)
                || (sidebar_revealable && input.sidebar_visible));
        if hold_outside && !input.outside_deadline_elapsed && !self.outside_hover_expired {
            if !self.outside_hover_pending {
                self.outside_hover_pending = true;
                self.outside_hover_serial = self.outside_hover_serial.wrapping_add(1);
                decision.schedule_outside = Some(RevealTimer {
                    serial: self.outside_hover_serial,
                    delay_ms: compact::OUTSIDE_FALLBACK_MS,
                });
            }
            decision.hold_outside_early_return = true;
            return decision;
        }
        if !hold_outside {
            if self.outside_hover_pending {
                self.outside_hover_pending = false;
                self.outside_hover_serial = self.outside_hover_serial.wrapping_add(1);
            }
            self.outside_hover_expired = false;
        }

        let on_native_caption = on_native_caption(input, point);
        let toolbar_hover = widen_top(input.toolbar_hover, input.client, input.toolbar_visible);
        let on_caption_edge = on_caption_edge(input, point);
        let on_sidebar = on_sidebar(input, point);
        let sidebar = sidebar_revealable
            && (on_sidebar
                || ((input.keep_open || input.space_creation_owns_input) && input.sidebar_visible));
        let toolbar = (toolbar_revealable
            && ((input.owns_pointer && toolbar_hover.contains(point))
                || (input.keep_open && input.toolbar_visible)))
            || on_native_caption
            || (on_caption_edge && (!input.single || !on_sidebar))
            || (input.keep_open && input.caption_visible);

        if self.sidebar_hovered != sidebar || (sidebar && !input.sidebar_visible) {
            decision.sidebar_yielded =
                input.single && !sidebar && self.sidebar_hovered && on_caption_edge;
            self.sidebar_hovered = sidebar;
            decision.sidebar_reveal = Some(sidebar);
        }

        let delay_caption = input.single && input.caption_overlay && input.animations_enabled;
        if self.caption_hover_pending
            && self.toolbar_hovered == toolbar
            && delay_caption
            && !input.caption_delay_elapsed
        {
            return decision;
        }
        if self.toolbar_hovered == toolbar
            && !(input.caption_overlay && toolbar != input.caption_visible)
            && !input.caption_delay_elapsed
        {
            return decision;
        }
        self.toolbar_hovered = toolbar;
        self.caption_hover_serial = self.caption_hover_serial.wrapping_add(1);
        let serial = self.caption_hover_serial;
        self.caption_hover_pending = delay_caption
            && toolbar != input.caption_visible
            && !input.caption_delay_elapsed
            && !input.outside_deadline_elapsed;
        if self.caption_hover_pending {
            decision.schedule_caption = Some(RevealTimer {
                serial,
                delay_ms: compact::SINGLE_CAPTION_KEEP_HOVER_MS,
            });
        } else {
            decision.toolbar_reveal = Some(toolbar);
        }
        decision
    }

    /// The areas a pointer in the middle of the page has to reach before a
    /// reveal can answer it. `None` while something is revealed, held open or
    /// waiting, because then every move counts.
    #[must_use]
    pub fn resting(&self, input: &RevealHoverInput) -> Option<[Rect; 5]> {
        let waiting = self.sidebar_hovered
            || self.toolbar_hovered
            || self.outside_hover_pending
            || self.caption_hover_pending
            || self.horizontal_leave != HorizontalLeave::None;
        let shown = (input.sidebar_visible && input.sidebar_overlays)
            || (input.toolbar_visible && input.toolbar_overlays)
            || (input.caption_visible && input.caption_overlay);
        if waiting
            || shown
            || input.keep_open
            || input.space_creation_owns_input
            || !input.owns_pointer
            || !input.client.contains(input.point)
        {
            return None;
        }
        let [left, right] = input.caption_bands;
        let areas = [
            widen_top(input.toolbar_hover, input.client, input.toolbar_visible),
            widen_top(input.caption_reveal, input.client, input.caption_visible),
            widen_sidebar(input.sidebar_hover, input),
            left,
            right,
        ];
        (!areas.iter().any(|area| area.contains(input.point))).then_some(areas)
    }

    /// Whether the revealed sidebar leaves with the Library that covers it.
    ///
    /// It stays only when the pointer is on it or something else holds it.
    /// `keep_open` must leave out the press that closed the Library: waiting
    /// for that press to end would slide the sidebar in just to hide it again.
    #[must_use]
    pub fn library_closed(&mut self, input: &RevealHoverInput) -> bool {
        let leaves = input.sidebar_visible
            && input.sidebar_overlays
            && !input.sidebar_visibility_overridden
            && !input.space_creation_owns_input
            && !input.keep_open
            && !on_sidebar(input, pointer_in_client(input));
        if leaves {
            self.sidebar_hovered = false;
        }
        leaves
    }

    fn evaluate_horizontal(
        &mut self,
        input: &RevealHoverInput,
        point: Point,
    ) -> RevealHoverDecision {
        let mut decision = RevealHoverDecision::default();
        let active = !input.horizontal_deactivated && input.foreground_owned;
        let visible = input.toolbar_visible;
        if !active {
            self.set_horizontal_revealed(false, visible, &mut decision);
            return decision;
        }
        let over_bar = input.toolbar_hover.contains(point)
            && (input.owns_pointer || (visible && !input.client.contains(point)));
        if over_bar || (visible && input.keep_open) {
            self.set_horizontal_revealed(true, visible, &mut decision);
            return decision;
        }
        if !visible {
            self.set_horizontal_revealed(false, visible, &mut decision);
            return decision;
        }
        let near_window = input
            .client
            .inset_edges(
                -compact::TOP_REVEAL_TRIGGER,
                0.0,
                -compact::TOP_REVEAL_TRIGGER,
                0.0,
            )
            .contains(point);
        let leave = if near_window {
            HorizontalLeave::Inside
        } else {
            HorizontalLeave::Outside
        };
        if input.horizontal_elapsed == leave {
            self.set_horizontal_revealed(false, visible, &mut decision);
            return decision;
        }
        if self.horizontal_leave == leave {
            return decision;
        }
        self.horizontal_leave = leave;
        self.horizontal_hide_serial = self.horizontal_hide_serial.wrapping_add(1);
        decision.schedule_horizontal = Some(HorizontalLeaveTimer {
            serial: self.horizontal_hide_serial,
            leave,
            delay_ms: if near_window {
                compact::TOP_HOVER_LEAVE_MS
            } else {
                compact::TOP_WINDOW_LEAVE_MS
            },
        });
        decision
    }

    fn set_horizontal_revealed(
        &mut self,
        reveal: bool,
        visible: bool,
        decision: &mut RevealHoverDecision,
    ) {
        if self.horizontal_leave != HorizontalLeave::None {
            self.horizontal_leave = HorizontalLeave::None;
            self.horizontal_hide_serial = self.horizontal_hide_serial.wrapping_add(1);
        }
        if self.toolbar_hovered != reveal || visible != reveal {
            self.toolbar_hovered = reveal;
            decision.toolbar_reveal = Some(reveal);
        }
    }

    /// Drops a pending caption delay and horizontal leave when a native move,
    /// size or system-menu loop starts or ends (`shell_view.cpp:354-381`).
    pub const fn cancel_for_frame_loop(&mut self) {
        self.caption_hover_serial = self.caption_hover_serial.wrapping_add(1);
        self.caption_hover_pending = false;
        if !matches!(self.horizontal_leave, HorizontalLeave::None) {
            self.horizontal_leave = HorizontalLeave::None;
            self.horizontal_hide_serial = self.horizontal_hide_serial.wrapping_add(1);
        }
    }

    /// Consumes a fired outside-hold timer (`shell_view.cpp:3445-3452`).
    pub fn finish_outside_timer(&mut self, serial: u64) -> bool {
        if serial != self.outside_hover_serial {
            return false;
        }
        self.outside_hover_pending = false;
        self.outside_hover_expired = true;
        true
    }

    /// Consumes a fired caption-delay timer (`shell_view.cpp:3554-3559`).
    pub fn finish_caption_timer(&mut self, serial: u64) -> bool {
        if serial != self.caption_hover_serial {
            return false;
        }
        self.caption_hover_pending = false;
        true
    }

    /// Consumes a fired horizontal leave timer (`shell_view.cpp:3151-3160`).
    pub fn finish_horizontal_timer(
        &mut self,
        serial: u64,
        saved_interaction: u64,
        leave: HorizontalLeave,
    ) -> Option<HorizontalLeave> {
        if serial != self.horizontal_hide_serial {
            return None;
        }
        self.horizontal_leave = HorizontalLeave::None;
        Some(if saved_interaction == self.input_interaction {
            leave
        } else {
            HorizontalLeave::None
        })
    }

    /// Clears pending flags and invalidates all timer serials when hiding the shell.
    pub fn reset(&mut self) {
        self.sidebar_hovered = false;
        self.toolbar_hovered = false;
        self.outside_hover_pending = false;
        self.outside_hover_expired = false;
        self.outside_hover_serial = self.outside_hover_serial.wrapping_add(1);
        self.caption_hover_pending = false;
        self.caption_hover_serial = self.caption_hover_serial.wrapping_add(1);
        self.horizontal_leave = HorizontalLeave::None;
        self.horizontal_hide_serial = self.horizontal_hide_serial.wrapping_add(1);
    }
}

/// Action requested by [`RevealRetractState`] (`shell.cpp:854-924`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealRetractAction {
    None,
    ApplyNow(bool),
    ScheduleDelay { serial: u64, delay_ms: u64 },
    DeferZero { serial: u64 },
}

/// Serial-guarded delayed retract state machine for sidebar and toolbar reveals
/// (`Shell::OnSidebarRevealChanged` and `OnToolbarRevealChanged`, `shell.cpp:854-924`).
#[derive(Clone, Debug, Default)]
pub struct RevealRetractState {
    sidebar_serial: u64,
    toolbar_serial: u64,
}

impl RevealRetractState {
    /// Transitions sidebar reveal state when the hover target changes (`shell.cpp:854-875`).
    #[must_use]
    pub fn on_sidebar_reveal_changed(
        &mut self,
        locked: bool,
        current_revealed: bool,
        revealed: bool,
    ) -> RevealRetractAction {
        if locked {
            return RevealRetractAction::None;
        }
        self.sidebar_serial = self.sidebar_serial.wrapping_add(1);
        if revealed {
            if current_revealed {
                RevealRetractAction::None
            } else {
                RevealRetractAction::ApplyNow(true)
            }
        } else if current_revealed {
            RevealRetractAction::ScheduleDelay {
                serial: self.sidebar_serial,
                delay_ms: compact::SIDEBAR_KEEP_HOVER_MS,
            }
        } else {
            RevealRetractAction::None
        }
    }

    /// Returns whether a delayed sidebar hide timer for `serial` should still hide.
    #[must_use]
    pub const fn complete_sidebar_hide(&self, serial: u64, current_revealed: bool) -> bool {
        current_revealed && serial == self.sidebar_serial
    }

    /// Cancels any queued sidebar hide timer (e.g. `ToggleSidebar`, `shell.cpp:897`).
    pub const fn bump_sidebar_serial(&mut self) {
        self.sidebar_serial = self.sidebar_serial.wrapping_add(1);
    }

    /// Transitions toolbar reveal state when the hover target changes (`shell.cpp:902-924`).
    #[must_use]
    pub fn on_toolbar_reveal_changed(
        &mut self,
        immediate_hide: bool,
        current_revealed: bool,
        revealed: bool,
    ) -> RevealRetractAction {
        self.toolbar_serial = self.toolbar_serial.wrapping_add(1);
        if revealed {
            if current_revealed {
                RevealRetractAction::None
            } else {
                RevealRetractAction::ApplyNow(true)
            }
        } else if current_revealed {
            if immediate_hide {
                RevealRetractAction::ApplyNow(false)
            } else {
                RevealRetractAction::DeferZero {
                    serial: self.toolbar_serial,
                }
            }
        } else {
            RevealRetractAction::None
        }
    }

    /// Returns whether a deferred toolbar hide task for `serial` should still hide.
    #[must_use]
    pub const fn complete_toolbar_hide(&self, serial: u64, current_revealed: bool) -> bool {
        current_revealed && serial == self.toolbar_serial
    }

    /// Invalidates any pending sidebar or toolbar retract tasks.
    pub const fn reset(&mut self) {
        self.sidebar_serial = self.sidebar_serial.wrapping_add(1);
        self.toolbar_serial = self.toolbar_serial.wrapping_add(1);
    }
}

fn pointer_in_client(input: &RevealHoverInput) -> Point {
    let mut point = input.point;
    if input.owns_pointer && !input.client.is_empty() && input.zoomed {
        // The maximized native frame can extend beyond the client rectangle
        // (`shell_view.cpp:3418-3424`).
        let max_x = input.client.right().next_down().max(input.client.x);
        let max_y = input.client.bottom().next_down().max(input.client.y);
        point.x = point.x.clamp(input.client.x, max_x);
        point.y = point.y.clamp(input.client.y, max_y);
    }
    point
}

fn on_native_caption(input: &RevealHoverInput, point: Point) -> bool {
    input.owns_pointer
        && input.caption_visible
        && input.native_caption_visible
        && input.caption_bands.iter().any(|band| band.contains(point))
}

fn on_caption_edge(input: &RevealHoverInput, point: Point) -> bool {
    input.owns_pointer
        && widen_top(input.caption_reveal, input.client, input.caption_visible).contains(point)
}

/// In Only Sidebar the top edge wins, even over an open floating sidebar
/// (`shell_view.cpp:3515-3519`).
fn on_sidebar(input: &RevealHoverInput, point: Point) -> bool {
    input.owns_pointer
        && !on_native_caption(input, point)
        && widen_sidebar(input.sidebar_hover, input).contains(point)
        && (!input.single || !on_caption_edge(input, point))
}

fn widen_top(hover: Rect, client: Rect, visible: bool) -> Rect {
    if hover.is_empty() {
        return hover;
    }
    let left = client.x.max(hover.x - compact::EDGE_LEEWAY);
    let right = client.right().min(hover.right() + compact::EDGE_LEEWAY);
    let height = if visible {
        hover.height
    } else {
        client.height.min(hover.height.max(compact::EDGE_DISTANCE))
    };
    Rect {
        x: left,
        y: hover.y,
        width: right - left,
        height,
    }
}

fn widen_sidebar(mut sidebar_hover: Rect, input: &RevealHoverInput) -> Rect {
    if !sidebar_hover.is_empty() && !input.sidebar_visible {
        let width = input
            .client
            .width
            .min(sidebar_hover.width.max(compact::EDGE_DISTANCE));
        if input.sidebar_on_right {
            sidebar_hover.x = input.client.right() - width;
        }
        sidebar_hover.width = width;
        // The docked toolbar owns its entire top row (`shell_view.cpp:3502-3513`).
        let top_leeway =
            if input.vertical_top_toolbar && input.toolbar_visible && !input.toolbar_overlays {
                (sidebar_hover.y - input.toolbar_island.bottom()).clamp(0.0, compact::EDGE_LEEWAY)
            } else {
                compact::EDGE_LEEWAY
            };
        sidebar_hover = sidebar_hover.inset_edges(0.0, -top_leeway, 0.0, -compact::EDGE_LEEWAY);
    }
    sidebar_hover
}

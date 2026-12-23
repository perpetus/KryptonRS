use crate::core::{geometry::Rect, ids::TabId};

use super::{MultiPageError, finite_rect, split::MAX_SPLIT_MEMBERS};

/// Identifies a glance and rejects delayed callbacks from older glances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlanceIdentity {
    pub parent: TabId,
    pub child: TabId,
    pub generation: u64,
}

/// A glance may keep its departure tab until the browser confirms unload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlancePhase {
    #[default]
    Closed,
    Open(GlanceIdentity),
    Closing {
        identity: GlanceIdentity,
        departure: Option<TabId>,
    },
}

/// Current glance and the watermark left by previous interactions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlanceState {
    phase: GlancePhase,
    generation: u64,
    pub prompt_due: bool,
    pub prompt_bounds: Rect,
}

impl GlanceState {
    /// Closes an interaction while retaining its generation watermark.
    #[must_use]
    pub fn closed_at(generation: u64) -> Self {
        Self {
            generation,
            ..Self::default()
        }
    }

    /// Accepts a browser's active or closing phase without replaying local edits.
    pub fn from_active_phase(phase: GlancePhase) -> Result<Self, MultiPageError> {
        let identity = match phase {
            GlancePhase::Open(identity) => identity,
            GlancePhase::Closing {
                identity,
                departure,
            } if departure != Some(identity.child) => identity,
            GlancePhase::Closed | GlancePhase::Closing { .. } => {
                return Err(MultiPageError::InvalidTransition);
            }
        };
        if identity.generation == 0 || identity.parent == identity.child {
            return Err(MultiPageError::InvalidTransition);
        }
        Ok(Self {
            phase,
            generation: identity.generation,
            ..Self::default()
        })
    }

    /// Whether the glance is active or waiting for an unload response.
    #[must_use]
    pub const fn phase(self) -> GlancePhase {
        self.phase
    }

    /// The current or most recently closed glance's generation.
    #[must_use]
    pub const fn generation(self) -> u64 {
        self.generation
    }

    /// The active identity is retained during unload.
    #[must_use]
    pub const fn identity(self) -> Option<GlanceIdentity> {
        match self.phase {
            GlancePhase::Closed => None,
            GlancePhase::Open(identity) | GlancePhase::Closing { identity, .. } => Some(identity),
        }
    }
}

/// A browser or user interaction acting on a glance identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceEdit {
    Open(GlanceIdentity),
    Reuse(GlanceIdentity),
    RequestClose {
        identity: GlanceIdentity,
        departure: Option<TabId>,
    },
    CancelClose(GlanceIdentity),
    Closed(GlanceIdentity),
    Expand(GlanceIdentity),
    Split {
        identity: GlanceIdentity,
        parent_members: usize,
    },
}

/// Reduces a glance edit. A late close cannot dismiss a newer glance.
pub fn reduce_glance(state: GlanceState, edit: GlanceEdit) -> Result<GlanceState, MultiPageError> {
    use MultiPageError::{Full, InvalidTransition, StaleRevision};

    let identity = match edit {
        GlanceEdit::Open(identity) => {
            if !matches!(state.phase, GlancePhase::Closed)
                || identity.parent == identity.child
                || identity.generation <= state.generation
            {
                return Err(InvalidTransition);
            }
            return Ok(GlanceState {
                phase: GlancePhase::Open(identity),
                generation: identity.generation,
                ..GlanceState::default()
            });
        }
        GlanceEdit::Reuse(identity)
        | GlanceEdit::RequestClose { identity, .. }
        | GlanceEdit::CancelClose(identity)
        | GlanceEdit::Closed(identity)
        | GlanceEdit::Expand(identity)
        | GlanceEdit::Split { identity, .. } => identity,
    };
    if state.identity() != Some(identity) {
        return Err(StaleRevision);
    }
    if let GlanceEdit::Split { parent_members, .. } = edit
        && !(1..MAX_SPLIT_MEMBERS).contains(&parent_members)
    {
        return Err(Full);
    }

    match (state.phase, edit) {
        (GlancePhase::Open(_), GlanceEdit::Reuse(_)) => Ok(state),
        (GlancePhase::Open(_), GlanceEdit::RequestClose { departure, .. })
            if departure != Some(identity.child) =>
        {
            Ok(GlanceState {
                phase: GlancePhase::Closing {
                    identity,
                    departure,
                },
                ..state
            })
        }
        (GlancePhase::Closing { .. }, GlanceEdit::CancelClose(_)) => Ok(GlanceState {
            phase: GlancePhase::Open(identity),
            ..state
        }),
        (GlancePhase::Closing { .. }, GlanceEdit::Closed(_))
        | (GlancePhase::Open(_), GlanceEdit::Expand(_) | GlanceEdit::Split { .. }) => {
            Ok(GlanceState {
                generation: state.generation,
                ..GlanceState::default()
            })
        }
        _ => Err(InvalidTransition),
    }
}

/// The glance child is presented through the parent tab until closure.
#[must_use]
pub fn presented_tab(active: Option<TabId>, glance: GlanceState) -> Option<TabId> {
    match glance.identity() {
        Some(identity) if active == Some(identity.child) => Some(identity.parent),
        _ => active,
    }
}

/// Bounds of the glance, its controls and its hosted page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlanceGeometry {
    pub frame: Rect,
    pub toolbar: Rect,
    pub page: Rect,
}

/// Metrics for the glance control column and centered page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlanceLayoutSpec {
    pub width_ratio: f32,
    pub controls_top: f32,
    pub controls_padding: f32,
    pub button_size: f32,
    pub button_gap: f32,
}

/// Places an inset glance and reserves space for the top toolbar.
pub fn layout_glance(
    parent: Rect,
    inset: f32,
    toolbar_height: f32,
) -> Result<GlanceGeometry, MultiPageError> {
    if !finite_rect(parent) || !nonnegative(inset) || !nonnegative(toolbar_height) {
        return Err(MultiPageError::InvalidGeometry);
    }
    let horizontal = inset.min(parent.width / 2.0);
    let vertical = inset.min(parent.height / 2.0);
    let frame = parent.inset_edges(horizontal, vertical, horizontal, vertical);
    let height = toolbar_height.min(frame.height);
    Ok(GlanceGeometry {
        frame,
        toolbar: Rect { height, ..frame },
        page: Rect {
            y: frame.y + height,
            height: frame.height - height,
            ..frame
        },
    })
}

/// Places the controls beside the centered glance page, constrained to the parent.
pub fn layout_glance_with_controls(
    parent: Rect,
    spec: GlanceLayoutSpec,
    controls_on_left: bool,
) -> Result<GlanceGeometry, MultiPageError> {
    if !(finite_rect(parent)
        && spec.width_ratio > 0.0
        && spec.width_ratio <= 1.0
        && nonnegative(spec.controls_top)
        && nonnegative(spec.controls_padding)
        && spec.button_size > 0.0
        && spec.button_size.is_finite()
        && nonnegative(spec.button_gap))
    {
        return Err(MultiPageError::InvalidGeometry);
    }
    let width = parent.width * spec.width_ratio;
    let page = Rect {
        x: parent.x + (parent.width - width) / 2.0,
        width,
        ..parent
    };
    let column_width = spec.button_size + 2.0 * spec.controls_padding;
    let column_height =
        3.0 * spec.button_size + 2.0 * spec.button_gap + 2.0 * spec.controls_padding;
    if !column_width.is_finite() || !column_height.is_finite() {
        return Err(MultiPageError::InvalidGeometry);
    }
    let width = column_width.min(parent.width);
    let height = column_height.min(parent.height);
    let left = if controls_on_left {
        page.x - width
    } else {
        page.right()
    };
    let controls = Rect {
        x: left.clamp(parent.x, (parent.right() - width).max(parent.x)),
        y: parent.y + spec.controls_top.min(parent.height - height),
        width,
        height,
    };
    let x = page.x.min(controls.x);
    let y = page.y.min(controls.y);
    Ok(GlanceGeometry {
        frame: Rect {
            x,
            y,
            width: page.right().max(controls.right()) - x,
            height: page.bottom().max(controls.bottom()) - y,
        },
        toolbar: controls,
        page,
    })
}

/// Places a centered pane header inside the pane.
#[must_use]
pub fn pane_header_bounds(pane: Rect, width: f32, height: f32) -> Rect {
    if !finite_rect(pane) || !nonnegative(width) || !nonnegative(height) {
        return Rect::default();
    }
    let width = width.min(pane.width);
    Rect {
        x: pane.x + (pane.width - width) / 2.0,
        width,
        height: height.min(pane.height),
        ..pane
    }
}

/// Places the pane controls at the logical trailing edge.
#[must_use]
pub fn pane_controls_bounds(pane: Rect, size: f32, right_to_left: bool) -> Rect {
    if !finite_rect(pane) || !nonnegative(size) {
        return Rect::default();
    }
    let width = pane.width.min(size);
    Rect {
        x: if right_to_left {
            pane.x
        } else {
            pane.right() - width
        },
        width,
        height: pane.height.min(size),
        ..pane
    }
}

fn nonnegative(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

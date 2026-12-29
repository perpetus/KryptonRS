//! Motion timings, cubic-bezier curves, springs, and motion-policy scaling
//! from `design/tokens.json` and `design/tokens/appearance-controls.json`.

use std::time::{Duration, Instant};

/// Timing and geometry of suggestion row replacement.
pub mod suggestion_replace {
    use std::{f32::consts::TAU, time::Duration};

    use gpui::SpringConfig;

    /// One row's rise and fade.
    pub const ENTER: Duration = Duration::from_millis(220);
    /// Separation between new rows in reading order.
    pub const STAGGER: Duration = Duration::from_millis(18);
    /// Initial vertical offset in DIPs.
    pub const RISE: f32 = 12.0;
    /// Initial Gaussian standard deviation in DIPs.
    pub const BLUR: f32 = 10.0;
    /// One row's change from its old content to its new content.
    pub const REPLACE: Duration = Duration::from_millis(180);
    /// Separation between changing rows in reading order.
    pub const REPLACE_STAGGER: Duration = Duration::from_millis(12);
    /// Strongest Gaussian standard deviation of a changing row in DIPs.
    pub const REPLACE_BLUR: f32 = 4.0;
    /// Disable blur below this threshold.
    pub const BLUR_MIN: f32 = 0.05;
    /// Spring rest tolerance in DIPs.
    pub const REST: f32 = 0.5;
    /// Maximum elapsed time applied on a delayed frame.
    pub const MAX_STEP: Duration = Duration::from_millis(64);
    const OMEGA: f32 = TAU / 0.22;
    /// 0.22 s period, 0.04 bounce and unit mass.
    pub const HEIGHT: SpringConfig = SpringConfig::new(OMEGA * OMEGA, 1.92 * OMEGA, 1.0);
}

/// Command launcher spring and pending suggestion timings.
pub mod launcher;

/// Core motion durations from `motion` in `design/tokens.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionTokens {
    pub enabled: bool,
    pub fast_ms: f32,
    pub normal_ms: f32,
    pub slow_ms: f32,
    pub compact_ms: f32,
    pub seamless_toolbar_ms: f32,
}

impl MotionTokens {
    /// Default Krypton motion durations.
    pub const KRYPTON: Self = Self {
        enabled: true,
        fast_ms: 100.0,
        normal_ms: 200.0,
        slow_ms: 320.0,
        compact_ms: 150.0,
        seamless_toolbar_ms: 180.0,
    };
}

/// Reference sidebar drag settle duration before applying motion policy.
pub const SIDEBAR_DRAG_SETTLE_MS: f32 = 100.0;

/// The motion specification's confirmed bookmark feedback duration.
pub const BOOKMARK_PULSE_MS: f32 = 180.0;
/// Starting scale of an anchored popup in the motion specification.
pub const ANCHORED_POPUP_SCALE: f32 = 0.97;
/// Starting translation along the resolved popup placement axis.
pub const ANCHORED_POPUP_OFFSET: gpui::Pixels = gpui::px(4.0);
/// Exit duration for custom-material arrow panels.
pub const ARROW_PANEL_EXIT_MS: f32 = 110.0;
/// Entry duration of a custom-material arrow panel.
pub const ARROW_PANEL_ENTER_MS: f32 = 140.0;
/// Entry duration of a list that opens over its field.
pub const DROPDOWN_ENTER_MS: f32 = 140.0;
/// Scale of the final arrow-panel frame.
pub const ARROW_PANEL_EXIT_SCALE: f32 = 0.6;
/// Physical layout offset of the final frame, before DPI adjustment.
pub const ARROW_PANEL_EXIT_TRAVEL: gpui::Pixels = gpui::px(4.0);

/// Shared popup entrance clock and geometry for the card and its backdrop.
#[derive(Clone, Copy)]
pub struct PopupEntranceMotion {
    /// Logical start time before either render target begins drawing.
    pub started: Instant,
    /// Duration after motion policy is applied.
    pub duration: Duration,
    /// Pivot in logical popup client coordinates.
    pub pivot: gpui::Point<gpui::Pixels>,
    /// Starting translation towards the anchor.
    pub from_offset: gpui::Point<gpui::Pixels>,
    /// Initial uniform scale.
    pub from_scale: f32,
    /// Curve shared by the material and its foreground.
    pub curve: PopupEntranceCurve,
}

/// Progress curve shared by popup content and native composition targets.
#[derive(Clone, Copy)]
pub enum PopupEntranceCurve {
    /// Standard anchored-popup easing.
    Bezier(CubicBezier),
    /// Analytical step response sampled over its natural settle duration.
    Spring(gpui::SpringConfig, Duration),
}

impl PopupEntranceCurve {
    /// Returns normalized progress, including spring overshoot before settling.
    #[must_use]
    pub fn evaluate(self, phase: f32) -> f32 {
        if phase >= 1.0 {
            return 1.0;
        }
        match self {
            Self::Bezier(curve) => curve.evaluate(phase),
            Self::Spring(config, natural_duration) => {
                config
                    .step(
                        gpui::SpringState::default(),
                        1.0,
                        natural_duration.as_secs_f32() * phase,
                    )
                    .position
            }
        }
    }
}

/// Sidebar neighbour transforms during pointer tracking.
pub const SIDEBAR_DRAG_SHIFT_MS: f32 = 100.0;
/// A tab's row opening for a dragged tab, and closing again.
pub const SPLIT_PREVIEW_MS: f32 = 160.0;
/// A dragged tab changing between its row and its icon.
pub const TAB_GHOST_ICON_MS: f32 = 260.0;
pub const TAB_GHOST_ROW_MS: f32 = 120.0;
/// Scales the two shapes start from.
pub const TAB_GHOST_ICON_SCALE: f32 = 0.6;
pub const TAB_GHOST_ROW_SCALE: f32 = 0.96;
/// Validity window for a host publication that acknowledges a drag.
pub const SIDEBAR_DROP_PUBLICATION_MS: f32 = 300.0;
/// Vertical row entrance and unrelated authoritative reorder durations.
pub const SIDEBAR_ROW_INSERT_MS: f32 = 180.0;
/// Visible sidebar tab removal duration from the motion specification.
pub const SIDEBAR_ROW_REMOVE_MS: f32 = 160.0;
pub const SIDEBAR_ROW_REORDER_MS: f32 = 200.0;
/// Essential reflow duration (`essentialsGrid.reflowMs`).
pub const ESSENTIAL_REFLOW_MS: f32 = 300.0;
/// Shared tab pin/unpin settle duration from the motion specification.
pub const SIDEBAR_PIN_MS: f32 = 280.0;
/// Workspace backdrop blend duration from the reference workspace-switch preference.
pub const WORKSPACE_BLEND_MS: f32 = 250.0;
/// How long one mouse wheel notch glides.
pub const WHEEL_GLIDE_MS: f32 = 120.0;
/// How long a text field's caret takes to its new place.
pub const CARET_GLIDE_MS: f32 = 80.0;
/// Copy acknowledgement artwork fade from the motion specification.
pub const COPY_FEEDBACK_MS: f32 = 160.0;
/// Download completion badge handoff from the motion specification.
pub const DOWNLOAD_COMPLETE_MS: f32 = 200.0;
/// Media artwork crossfade from the motion specification.
pub const MEDIA_ARTWORK_FADE_MS: f32 = 250.0;

/// Folder expansion and collapse durations.
pub const SIDEBAR_FOLDER_OPEN_MS: f32 = 200.0;
pub const SIDEBAR_FOLDER_CLOSE_MS: f32 = 160.0;
/// Initial vertical translation for an inserted row, in DIPs.
pub const SIDEBAR_ROW_INSERT_OFFSET: f32 = -6.0;

/// Download shelf entry easing across the six source keyframes.
pub const DOWNLOAD_ENTRY_KEYS: [(f32, f32); 6] = [
    (0.0, 0.0),
    (0.12, 0.34),
    (0.24, 0.70),
    (0.38, 0.93),
    (0.55, 1.03),
    (1.0, 1.0),
];

/// Motion-spec selection transition for the tab switcher.
pub const SWITCHER_SELECTION_MS: f32 = 120.0;
/// Ctrl+Tab entrance from the motion specification.
pub const SWITCHER_ENTRANCE_MS: f32 = 120.0;
/// Maximum enlargement of the selected preview.
pub const SWITCHER_SELECTION_SCALE: f32 = 0.04;

/// User-selected animation speed multiplier (`appearance-controls.json`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionSpeed {
    /// `slowMotionScale` (1.5x).
    Slow,
    /// `1.0x`.
    #[default]
    Standard,
    /// `quickMotionScale` (0.67x).
    Quick,
}

impl MotionSpeed {
    /// Returns the duration multiplier matching `ResolveMotionScale`.
    #[must_use]
    pub const fn scale(self) -> f32 {
        match self {
            Self::Slow => 1.5,
            Self::Standard => 1.0,
            Self::Quick => 0.67,
        }
    }
}

/// User-selected reduced-motion policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReduceMotion {
    /// Follow the OS reduced-motion setting.
    #[default]
    System,
    /// Always disable non-essential motion.
    Always,
    /// Always allow motion (except under high contrast).
    Never,
}

/// Critically damped spring at a given fraction of its visual duration.
#[must_use]
pub fn critical_spring(fraction: f32) -> f32 {
    // The reference settles at one percent residual, then snaps the final key.
    // This is the root of exp(-t) * (1 + t) = 0.01.
    const SETTLE: f32 = 6.638_352;
    if fraction >= 1.0 {
        return 1.0;
    }
    let time = fraction.max(0.0) * SETTLE;
    1.0 - (-time).exp() * (1.0 + time)
}

/// A CSS-style cubic-bezier easing curve `(x1, y1, x2, y2)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Constructs a cubic-bezier curve from four control-point coordinates.
    #[must_use]
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    /// Evaluates the curve at normalized time `t` (`0.0..=1.0`).
    ///
    /// Uses Newton-Raphson refinement with a bisection fallback so curves with
    /// steep slopes or overshoot (`y` outside `0..=1`, such as
    /// `onboarding.cardBezier`) converge accurately.
    #[must_use]
    pub fn evaluate(self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }

        let sample_x = |u: f32| {
            let inv = 1.0 - u;
            3.0 * inv * inv * u * self.x1 + 3.0 * inv * u * u * self.x2 + u * u * u
        };
        let sample_dx = |u: f32| {
            let inv = 1.0 - u;
            3.0 * inv * inv * self.x1
                + 6.0 * inv * u * (self.x2 - self.x1)
                + 3.0 * u * u * (1.0 - self.x2)
        };
        let sample_y = |u: f32| {
            let inv = 1.0 - u;
            3.0 * inv * inv * u * self.y1 + 3.0 * inv * u * u * self.y2 + u * u * u
        };

        let mut u = t;
        for _ in 0..6 {
            let err = sample_x(u) - t;
            if err.abs() < 1e-5 {
                return sample_y(u);
            }
            let slope = sample_dx(u);
            if slope.abs() < 1e-5 {
                break;
            }
            u = (u - err / slope).clamp(0.0, 1.0);
        }

        let mut low = 0.0_f32;
        let mut high = 1.0_f32;
        u = t;
        for _ in 0..12 {
            let x = sample_x(u);
            if (x - t).abs() < 1e-5 {
                break;
            }
            if x < t {
                low = u;
            } else {
                high = u;
            }
            u = low.midpoint(high);
        }
        sample_y(u)
    }

    /// Converts this curve into an easing closure accepted by GPUI's
    /// `Animation::with_easing`.
    pub fn easing(self) -> impl Fn(f32) -> f32 + 'static {
        move |t| self.evaluate(t)
    }
}

/// Damping ratio and undamped period (milliseconds) for KryptonUI springs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {
    pub damping_ratio: f32,
    pub period_ms: f32,
}

/// One sampled keyframe on the compact sidebar spring curve (`compact.sidebarSpring`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSample {
    pub time: f32,
    pub progress: f32,
}

/// Evaluates a piecewise-linear sampled spring curve at normalized `t`.
#[must_use]
pub fn evaluate_samples(samples: &[SpringSample], t: f32) -> f32 {
    if t <= 0.0 || samples.is_empty() {
        return 0.0;
    }
    let mut prev_t = 0.0_f32;
    let mut prev_p = 0.0_f32;
    for sample in samples {
        if t <= sample.time {
            let span = (sample.time - prev_t).max(1e-6);
            let frac = (t - prev_t) / span;
            return prev_p + (sample.progress - prev_p) * frac;
        }
        prev_t = sample.time;
        prev_p = sample.progress;
    }
    prev_p
}

/// Converts a scaled millisecond token into a [`Duration`].
#[must_use]
pub fn scaled_duration(ms: f32, speed: MotionSpeed) -> Duration {
    let scaled = (ms * speed.scale()).max(0.0);
    Duration::from_secs_f32(scaled / 1000.0)
}

/// Named easing curves from `design/tokens.json` and `design/tokens/*.json`.
pub mod curves {
    use super::{CubicBezier, SpringParams, SpringSample};

    pub const ICON_PACK_SWAP: CubicBezier = CubicBezier::new(0.1, 0.9, 0.2, 1.0);
    /// WinUI's easing for implicit property transitions.
    pub const WINUI_TRANSITION: CubicBezier = CubicBezier::new(0.8, 0.0, 0.2, 1.0);
    pub const ESSENTIALS_REFLOW: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
    pub const SWITCHER_SELECTION: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
    pub const SIDEBAR_DRAG_SETTLE: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
    /// Shared-element pin/unpin easing from the motion specification.
    pub const SIDEBAR_PIN: CubicBezier = CubicBezier::new(0.2, 0.8, 0.2, 1.0);
    /// Essential reflow (`essentialsGrid.reflowEasing`).
    pub const ESSENTIAL_REFLOW: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
    pub const SIDEBAR_DRAG_SHIFT: CubicBezier = CubicBezier::new(0.42, 0.0, 0.58, 1.0);
    /// The tab hover card on its way between tabs, and its fades.
    pub const TAB_PREVIEW: CubicBezier = CubicBezier::new(0.4, 0.0, 0.2, 1.0);
    /// A Space's tab list on its way in, over the backdrop's blend.
    pub const SPACE_SLIDE: CubicBezier = CubicBezier::new(0.22, 1.0, 0.36, 1.0);
    /// A text field's caret on its way to its new place.
    pub const CARET_GLIDE: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    pub const TAB_DRAG_SHIFT: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    pub const SPLIT_PREVIEW: CubicBezier = CubicBezier::new(0.2, 0.0, 0.0, 1.0);
    /// Runs a little past the full size before it settles.
    pub const TAB_GHOST_ICON: CubicBezier = CubicBezier::new(0.34, 1.56, 0.64, 1.0);
    /// Emphasized easing of a closing arrow panel.
    pub const ARROW_PANEL_EXIT: CubicBezier = CubicBezier::new(0.2, 0.0, 0.0, 1.0);
    pub const COMPACT_EASING: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    pub const COMPACT_TOP_SLIDE: CubicBezier = CubicBezier::new(0.2, 0.0, 0.0, 1.0);
    pub const COMPACT_TOOLBAR: CubicBezier = CubicBezier::new(0.42, 0.0, 0.58, 1.0);
    pub const FOLDER_MOTION: CubicBezier = CubicBezier::new(0.42, 0.0, 0.0, 1.0);
    pub const MEDIA_NOTE_FADE: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    pub const DOWNLOAD_SHELF_CLIP: CubicBezier = CubicBezier::new(0.22, 1.0, 0.36, 1.0);
    pub const DOWNLOAD_ARRIVAL: CubicBezier = CubicBezier::new(0.37, 0.0, 0.63, 1.0);
    pub const QUICK_WINDOW_LOADING: CubicBezier = CubicBezier::new(0.42, 0.0, 0.58, 1.0);
    pub const LIBRARY_SPACES_DRAG: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    pub const SHIMMER_EASE_IN: CubicBezier = CubicBezier::new(0.32, 0.0, 0.67, 0.0);
    pub const SHIMMER_EASE_OUT: CubicBezier = CubicBezier::new(0.33, 1.0, 0.68, 1.0);
    pub const LOADING_PROGRESS: CubicBezier =
        CubicBezier::new(1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);
    pub const LOADING_FADE: CubicBezier = CubicBezier::new(0.65, 0.0, 0.35, 1.0);
    pub const LOADING_STREAK_PULSE: CubicBezier = CubicBezier::new(0.455, 0.03, 0.515, 0.955);
    pub const LOADING_STREAK_EXIT: CubicBezier =
        CubicBezier::new(1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);
    pub const ONBOARDING_EASE_IN: CubicBezier = CubicBezier::new(0.42, 0.0, 1.0, 1.0);
    pub const ONBOARDING_EASE_OUT: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
    pub const ONBOARDING_FINISH: CubicBezier = CubicBezier::new(0.25, 0.1, 0.35, 1.0);
    pub const ONBOARDING_CARD: CubicBezier = CubicBezier::new(0.34, 1.56, 0.64, 1.0);
    pub const VOICE_FADE: CubicBezier = CubicBezier::new(0.45, 0.0, 0.55, 1.0);
    pub const VOICE_BREATHE: CubicBezier = CubicBezier::new(0.37, 0.0, 0.63, 1.0);
    pub const VOICE_ATTACK: CubicBezier = CubicBezier::new(0.25, 0.75, 0.45, 1.0);
    pub const VOICE_RELEASE: CubicBezier = CubicBezier::new(0.2, 0.65, 0.4, 1.0);
    pub const VOICE_SURGE: CubicBezier = CubicBezier::new(0.33, 0.5, 0.5, 1.0);

    pub const LIBRARY_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.7995,
        period_ms: 256.5,
    };
    pub const SPACE_CREATION_ENTER: SpringParams = SpringParams {
        damping_ratio: 1.0,
        period_ms: 300.0,
    };
    pub const ONBOARDING_RISE_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.6,
        period_ms: 360.0,
    };
    pub const ONBOARDING_WORD_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.7,
        period_ms: 540.0,
    };
    pub const ONBOARDING_ACTION_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.43,
        period_ms: 486.7,
    };
    pub const ONBOARDING_LAND_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.65,
        period_ms: 420.0,
    };
    pub const ONBOARDING_MORPH_SPRING: SpringParams = SpringParams {
        damping_ratio: 1.0,
        period_ms: 170.0,
    };
    pub const ONBOARDING_POINT_SPRING: SpringParams = SpringParams {
        damping_ratio: 0.7,
        period_ms: 255.0,
    };

    /// Sampled compact sidebar spring (`compact.sidebarSpring`).
    pub const COMPACT_SIDEBAR_SPRING: [SpringSample; 11] = [
        SpringSample {
            time: 0.05,
            progress: 0.058_151,
        },
        SpringSample {
            time: 0.10,
            progress: 0.188_662,
        },
        SpringSample {
            time: 0.15,
            progress: 0.344_288,
        },
        SpringSample {
            time: 0.20,
            progress: 0.497,
        },
        SpringSample {
            time: 0.30,
            progress: 0.743_381,
        },
        SpringSample {
            time: 0.40,
            progress: 0.894_782,
        },
        SpringSample {
            time: 0.50,
            progress: 0.971_397,
        },
        SpringSample {
            time: 0.59,
            progress: 1.000_679,
        },
        SpringSample {
            time: 0.73,
            progress: 1.010_904,
        },
        SpringSample {
            time: 0.90,
            progress: 1.006_372,
        },
        SpringSample {
            time: 1.00,
            progress: 1.003_4,
        },
    ];
}

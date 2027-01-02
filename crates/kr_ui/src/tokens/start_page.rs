//! The mark on the new tab page and in a chat.

/// How the mark comes in and how light moves over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkMotionTokens {
    /// One stroke's way.
    pub draw_ms: f32,
    pub draw_stagger_ms: f32,
    /// The light that passes over the finished mark.
    pub sweep_delay_ms: f32,
    pub sweep_ms: f32,
    /// One round of the light while an answer is on its way.
    pub run_ms: f32,
    /// Steps of that light per second.
    pub run_rate: f32,
}

/// Default motion.
pub const MARK_MOTION: MarkMotionTokens = MarkMotionTokens {
    draw_ms: 520.0,
    draw_stagger_ms: 175.0,
    sweep_delay_ms: 760.0,
    sweep_ms: 900.0,
    run_ms: 1500.0,
    run_rate: 45.0,
};

/// The page behind the mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartPageTokens {
    /// How much darker the page is than the Space's gradient around it.
    pub dim_dark: f32,
    pub dim_light: f32,
}

pub const START_PAGE: StartPageTokens = StartPageTokens {
    dim_dark: 0.24,
    dim_light: 0.07,
};

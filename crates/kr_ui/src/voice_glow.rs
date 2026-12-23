//! The dictation light's colours and bell, and the boundary for a platform
//! that can run it without drawing frames (`voice_glow.cpp`).

use gpui::{App, Bounds, Global, Pixels, Rgba, Window};

use crate::tokens::{
    search::VoiceGlowThemePalette,
    voice_glow::{FRINGES, LOBES, band},
};

/// A theme's colours after its hue, brightness and saturation chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceGlowColors {
    pub lobes: [Rgba; LOBES],
    pub band: [Rgba; FRINGES],
    pub core: Rgba,
}

impl VoiceGlowColors {
    /// The chain is linear, so the layers take filtered colours rather than a
    /// filter.
    #[must_use]
    pub fn new(theme: &VoiceGlowThemePalette) -> Self {
        let filter = ColorFilter::new(theme);
        Self {
            lobes: theme.palette.map(|color| filter.apply(color)),
            band: theme.band_colors.map(|color| filter.apply(color)),
            core: filter.apply(theme.core_color),
        }
    }

    /// The halo takes the ridge's colour, the band's last.
    #[must_use]
    pub const fn halo(&self) -> Rgba {
        let [.., ridge] = self.band;
        ridge
    }
}

/// The Filter Effects hue-rotate, brightness and saturate matrices.
struct ColorFilter {
    hue: [[f32; 3]; 3],
    saturate: [[f32; 3]; 3],
}

impl ColorFilter {
    fn new(theme: &VoiceGlowThemePalette) -> Self {
        const R: f32 = 0.213;
        const G: f32 = 0.715;
        const B: f32 = 0.072;
        let (s, c) = theme.hue.to_radians().sin_cos();
        let k = theme.brightness;
        let v = theme.saturation;
        Self {
            hue: [
                [
                    R + c * 0.787 - s * R,
                    G - c * G - s * G,
                    B - c * B + s * 0.928,
                ],
                [
                    R - c * R + s * 0.143,
                    G + c * 0.285 + s * 0.140,
                    B - c * B - s * 0.283,
                ],
                [
                    R - c * R - s * 0.787,
                    G - c * G + s * G,
                    B + c * 0.928 + s * B,
                ],
            ]
            .map(|row| row.map(|value| value * k)),
            saturate: [
                [R + 0.787 * v, G - G * v, B - B * v],
                [R - R * v, G + 0.285 * v, B - B * v],
                [R - R * v, G - G * v, B + 0.928 * v],
            ],
        }
    }

    fn apply(&self, color: Rgba) -> Rgba {
        let hued = multiply(&self.hue, [color.r, color.g, color.b]);
        let [r, g, b] = multiply(&self.saturate, hued).map(|channel| channel.clamp(0.0, 1.0));
        Rgba { r, g, b, a: 1.0 }
    }
}

fn multiply(matrix: &[[f32; 3]; 3], color: [f32; 3]) -> [f32; 3] {
    matrix.map(|row| row.iter().zip(color).map(|(m, c)| m * c).sum())
}

/// The band's bell over `t` in `[-1, 1]`: one at the centre and zero at both
/// ends. Its skew widens the right side and steepens the left.
#[must_use]
pub fn voice_bell(t: f32) -> f32 {
    let side = if t < 0.0 {
        1.0 - band::SKEW
    } else {
        1.0 + band::SKEW
    };
    let spread = (band::SPREAD * side).max(0.05);
    let value = (-(t.abs() / spread).powf(band::CURVE)).exp();
    let floor = (-(1.0 / spread).powf(band::CURVE)).exp();
    ((value - floor) / (1.0 - floor)).max(0.0)
}

/// Where the light goes: the inside of the bar's border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceGlowPlacement {
    /// Window-relative DIPs.
    pub bounds: Bounds<Pixels>,
    /// Corner radius inside the border.
    pub radius: Pixels,
    /// DIPs to physical pixels.
    pub scale: f32,
}

/// A light that a platform compositor animates by itself.
pub trait VoiceGlowVisual {
    /// Fades in from the current opacity, and starts the loops when they rest.
    fn show(
        &mut self,
        window: &Window,
        placement: VoiceGlowPlacement,
        theme: &VoiceGlowThemePalette,
    ) -> Result<(), String>;

    /// Follows the bar.
    fn place(&mut self, placement: VoiceGlowPlacement) -> Result<(), String>;

    /// Recolours a visible light.
    fn recolor(&mut self, theme: &VoiceGlowThemePalette) -> Result<(), String>;

    /// Raises the light to `level`, continuing from where it is.
    fn pulse(&mut self, level: f32) -> Result<(), String>;

    /// Starts the fade. The owner calls [`Self::stop`] once it has ended.
    fn fade_out(&mut self) -> Result<(), String>;

    /// Hides the light and stops every animation.
    fn stop(&mut self);
}

/// Constructor for one dictation light.
pub type VoiceGlowFactory = fn() -> Box<dyn VoiceGlowVisual>;

struct Factory(VoiceGlowFactory);

impl Global for Factory {}

/// Installs the platform's dictation light.
pub fn install_voice_glow_compositor(factory: VoiceGlowFactory, cx: &mut App) {
    cx.set_global(Factory(factory));
}

/// The platform's dictation light, when it has one.
#[must_use]
pub fn voice_glow_compositor(cx: &App) -> Option<VoiceGlowFactory> {
    cx.try_global::<Factory>().map(|factory| factory.0)
}

use crate::core::{color::Color, geometry::Point};
use crate::metrics::workspace_theme::DEFAULT_OPACITY;

/// Appearance mode requested by the workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ThemeScheme {
    #[default]
    System,
    Light,
    Dark,
}

/// How points on the colour dial relate to one another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ThemeHarmony {
    #[default]
    Floating,
    Complementary,
    SingleAnalogous,
    SplitComplementary,
    Analogous,
    Triadic,
}

/// How the colour dial selects a point's colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ThemeColorMode {
    #[default]
    Position,
    Lightness,
    Grayscale,
}

/// A workspace theme holds up to three dial points.
pub const MAX_THEME_POINTS: usize = 3;

/// Dial position and colour of one theme stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePoint {
    pub position: Point,
    pub color: Color,
}

impl Default for ThemePoint {
    fn default() -> Self {
        Self {
            position: Point { x: 0.5, y: 0.5 },
            color: Color::default(),
        }
    }
}

/// Browser-owned workspace appearance. Only the leading points are active.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTheme {
    pub customized: bool,
    pub scheme: ThemeScheme,
    pub harmony: ThemeHarmony,
    pub mode: ThemeColorMode,
    pub point_count: usize,
    pub opacity: f32,
    pub texture: f32,
    pub lightness: f32,
    pub points: [ThemePoint; MAX_THEME_POINTS],
}

impl Default for WorkspaceTheme {
    fn default() -> Self {
        Self {
            customized: false,
            scheme: ThemeScheme::System,
            harmony: ThemeHarmony::Floating,
            mode: ThemeColorMode::Position,
            point_count: 0,
            opacity: DEFAULT_OPACITY,
            texture: 0.0,
            lightness: 50.0,
            points: [ThemePoint::default(); MAX_THEME_POINTS],
        }
    }
}

/// An edit to the workspace colour dial, appearance or presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemeEdit {
    MovePrimary(Point),
    AddPoint(Point),
    CustomPoint(Color),
    RemovePoint(usize),
    CycleHarmony,
    Mode(ThemeColorMode),
    Lightness(f32),
    Scheme(ThemeScheme),
    Opacity(f32),
    Texture(f32),
    Preset(usize),
    PreviousPage,
    NextPage,
    SelectPoint(usize),
}

/// Clamps a normalized dial point to the circle.
#[must_use]
pub fn clamp_theme_point(mut point: Point) -> Point {
    if !point.x.is_finite() || !point.y.is_finite() {
        return ThemePoint::default().position;
    }
    let distance = (point.x - 0.5).hypot(point.y - 0.5);
    if distance > 0.5 {
        point.x = 0.5 + (point.x - 0.5) * 0.5 / distance;
        point.y = 0.5 + (point.y - 0.5) * 0.5 / distance;
    }
    point
}

/// Converts an HSL dial value to an opaque colour.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The source rounds the HSL colour channel to a byte"
)]
pub fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
    let hue = hue - hue.floor();
    let saturation = saturation.clamp(0.0, 1.0);
    let lightness = lightness.clamp(0.0, 1.0);
    let amplitude = saturation * lightness.min(1.0 - lightness);
    let channel = |offset: f32| {
        let k = (offset + hue * 12.0) % 12.0_f32;
        (255.0 * (lightness - amplitude * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))).round() as u8
    };
    Color::from_argb(255, channel(0.0), channel(8.0), channel(4.0))
}

/// Places an ordinary accent by hue and saturation, with its lightness recorded separately.
#[must_use]
#[expect(
    clippy::float_cmp,
    clippy::manual_midpoint,
    reason = "Hue branches identify the exact maximum channel and retain the source lightness arithmetic"
)]
pub fn theme_from_accent(color: Color, scheme: ThemeScheme) -> WorkspaceTheme {
    let mut theme = WorkspaceTheme {
        scheme,
        ..WorkspaceTheme::default()
    };
    if color.a() == 0 {
        return theme;
    }
    let [r, g, b] = [color.r(), color.g(), color.b()].map(|c| f32::from(c) / 255.0);
    let top = r.max(g).max(b);
    let low = r.min(g).min(b);
    let delta = top - low;
    let lightness = (top + low) / 2.0;
    let (hue, saturation) = if delta == 0.0 {
        (0.0, 0.0)
    } else {
        let hue = if top == r {
            ((g - b) / delta) % 6.0
        } else if top == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (hue, delta / (1.0 - (2.0 * lightness - 1.0).abs()))
    };
    let angle = hue * std::f32::consts::TAU / 6.0;
    let radius = saturation / 2.0;
    theme.point_count = 1;
    theme.points[0] = ThemePoint {
        position: clamp_theme_point(Point {
            x: 0.5 + radius * angle.cos(),
            y: 0.5 + radius * angle.sin(),
        }),
        color,
    };
    theme.lightness = lightness * 100.0;
    theme
}

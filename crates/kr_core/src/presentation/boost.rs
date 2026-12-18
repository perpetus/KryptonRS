//! Boost editor placement and color picker interactions.

use std::f32::consts::TAU;

use crate::core::{
    color::Color,
    geometry::{Point, Rect},
};
use crate::metrics::{boost as tokens, theme_presets::THEME_PRESETS};
use crate::model::{
    boost::{BOOST_FONTS, BoostAppearance, BoostDraft, BoostFont, BoostPaletteState, wrap_hue},
    workspace_theme::hsl,
};

const PALETTE_SIDE: f32 = tokens::PALETTE_SIZE - 2.0 * tokens::PALETTE_PADDING;
const PICKER_RADIUS: f32 = tokens::ORBIT_SIZE / (2.0 * PALETTE_SIDE);
const HUE_OFFSET: f32 = tokens::COLOR_HUE_OFFSET / 360.0;

/// Keep the editor in the client, using the origin if available or the trailing edge.
#[must_use]
pub fn place_boost_editor(mut client: Rect, origin: Option<Point>) -> Rect {
    client.width = client.width.max(0.0);
    client.height = client.height.max(0.0);
    // Palette, color tools, font grid, typography, Zap, Focus and Code.
    let font_rows = BOOST_FONTS.len().div_ceil(tokens::FONT_COLUMNS);
    let natural_height = tokens::HEADER_HEIGHT
        + tokens::FOOTER_HEIGHT
        + 2.0 * tokens::BORDER_WIDTH
        + tokens::BODY_PADDING_TOP
        + tokens::PADDING
        + tokens::PALETTE_SIZE
        + 5.0 * tokens::BUTTON_HEIGHT
        + font_rows as f32 * tokens::FONT_CELL_HEIGHT
        + 2.0 * tokens::FONT_PANEL_PADDING
        + 6.0 * tokens::GAP;
    let width = tokens::EDITOR_WIDTH.min(client.width);
    let height = natural_height.min(client.height);
    let at = origin
        .filter(|point| point.x.is_finite() && point.y.is_finite())
        .unwrap_or_else(|| Point {
            x: client.right() - width,
            y: client.y + (client.height - height) / 2.0,
        });
    Rect {
        x: at.x.min(client.right() - width).max(client.x),
        y: at.y.min(client.bottom() - height).max(client.y),
        width,
        height,
    }
}

/// One of the two handles in the Boost color picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoostColorPoint {
    Background,
    Foreground,
}

/// Handle positions in the normalized palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostPalettePoints {
    pub background: Point,
    pub foreground: Point,
}

/// Keep both handles at the saturation radius and the foreground rotated by its saved delta.
#[must_use]
pub fn boost_points(state: &BoostPaletteState) -> BoostPalettePoints {
    let radius = state.saturation * PICKER_RADIUS;
    let point = |hue: f32| {
        let angle = (hue - HUE_OFFSET) * TAU;
        Point {
            x: 0.5 + radius * angle.cos(),
            y: 0.5 + radius * angle.sin(),
        }
    };
    BoostPalettePoints {
        background: point(state.hue),
        foreground: point(state.hue + state.secondary_delta),
    }
}

/// Color under a normalized point on the spectrum.
#[must_use]
pub fn boost_spectrum_color(position: Point) -> Color {
    hsl(
        (position.y - 0.5).atan2(position.x - 0.5) / TAU + HUE_OFFSET,
        1.0,
        tokens::PRIMARY_LIGHTNESS,
    )
}

/// The foreground handle wins if the hit areas overlap.
#[must_use]
pub fn hit_boost_point(state: &BoostPaletteState, position: Point) -> Option<BoostColorPoint> {
    let points = boost_points(state);
    let hit = |point: Point, size: f32| {
        (point.x - position.x).hypot(point.y - position.y) * PALETTE_SIDE
            <= size / 2.0 + tokens::COLOR_HIT_SLOP
    };
    if hit(points.foreground, tokens::FOREGROUND_KNOB) {
        Some(BoostColorPoint::Foreground)
    } else if hit(points.background, tokens::BACKGROUND_KNOB) {
        Some(BoostColorPoint::Background)
    } else {
        None
    }
}

/// Move a picker handle and report whether the browser's color draft changed.
#[expect(
    clippy::float_cmp,
    reason = "Exact comparison tracks whether the stored palette parameters changed"
)]
pub fn move_boost_point(
    state: &mut BoostPaletteState,
    value: &mut BoostDraft,
    which: BoostColorPoint,
    position: Point,
) -> bool {
    if !position.x.is_finite() || !position.y.is_finite() {
        return false;
    }
    let dx = position.x - 0.5;
    let dy = position.y - 0.5;
    let distance = dx.hypot(dy);
    let hue = if distance > 0.0 {
        wrap_hue(dy.atan2(dx) / TAU + HUE_OFFSET)
    } else {
        state.hue
    };
    match which {
        BoostColorPoint::Background => {
            state.hue = hue;
            state.saturation = (distance / PICKER_RADIUS).clamp(0.0, 1.0);
        }
        BoostColorPoint::Foreground if distance > 0.0 => {
            state.secondary_delta = wrap_hue(hue - state.hue);
        }
        BoostColorPoint::Foreground => {}
    }
    let background = hsl(state.hue, state.saturation, tokens::PRIMARY_LIGHTNESS);
    let foreground = hsl(
        state.hue + state.secondary_delta,
        state.saturation,
        tokens::SECONDARY_LIGHTNESS,
    );
    let changed = value.background != background
        || value.foreground != foreground
        || !value.enabled
        || !value.color_enabled
        || value.auto_theme
        || !value.palette_set
        || value.palette_hue != state.hue
        || value.palette_distance != state.saturation
        || value.secondary_rotation != state.secondary_delta;
    value.background = background;
    value.foreground = foreground;
    value.enabled = true;
    value.appearance = BoostAppearance::Site;
    value.color_enabled = true;
    value.auto_theme = false;
    value.palette_set = true;
    value.palette_hue = state.hue;
    value.palette_distance = state.saturation;
    value.secondary_rotation = state.secondary_delta;
    changed
}

/// Map caller-supplied entropy to the pinned preset, font and control choices.
#[expect(
    clippy::indexing_slicing,
    reason = "Both preset indices are reduced modulo the fixed table length"
)]
pub fn randomize_boost(value: &mut BoostDraft, entropy: u32) {
    let mut index = entropy as usize % THEME_PRESETS.len();
    if THEME_PRESETS[index].color == value.background {
        index = (index + 1) % THEME_PRESETS.len();
    }
    let background = THEME_PRESETS[index].color;
    let brightness = 2126 * u32::from(background.r())
        + 7152 * u32::from(background.g())
        + 722 * u32::from(background.b());
    value.background = background;
    value.foreground = if brightness < 128 * 10_000 {
        tokens::DARK_TEXT
    } else {
        tokens::LIGHT_TEXT
    };
    value.accent = tokens::ACCENT;
    let font_index = (entropy >> 8) as usize % BOOST_FONTS.len();
    value.font = BoostFont::from_index(font_index).unwrap_or_default();
    value.appearance = BoostAppearance::Site;
    value.enabled = true;
    value.color_enabled = true;
    value.auto_theme = false;
    value.palette_set = false;
    let byte = |shift| ((entropy >> shift) & 255u32) as f32 / 255.0;
    value.brightness = byte(0);
    value.saturation = byte(8);
    value.contrast =
        tokens::CONTRAST_MIN + byte(16) * (tokens::CONTRAST_MAX - tokens::CONTRAST_MIN);
}

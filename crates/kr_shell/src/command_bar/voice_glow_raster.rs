//! CPU version of the dictation light, for windows without the system
//! compositor. It draws at half resolution on a background thread.
//!
//! The band's stacked strokes and their blur are one analytic profile across
//! the ridge, so a frame needs no blur pass.

use std::f32::consts::{SQRT_2, TAU};

use gpui::{Bounds, DevicePixels, Pixels, Rgba, Size, point, px, size};
use kr_ui::{
    tokens::{
        search::VoiceGlowThemePalette,
        voice_glow::{self as t, FRINGES, LOBES, band, bloom, inner, stroke},
    },
    voice_glow::{VoiceGlowColors, VoiceGlowPlacement, voice_bell},
};

use super::voice_glow_timeline::VoiceSample;

/// Raster pixels per physical pixel.
const RESOLUTION: f32 = 0.5;
/// Entries of a ridge profile, and how many cover one DIP.
const PROFILE: usize = 96;
const PROFILE_STEP: f32 = 2.0;
/// Composition blur radii span three standard deviations.
const HALO_SIGMA: f32 = band::HALO_BLUR / 3.0;

/// One frame to draw.
pub(super) struct VoiceFrame {
    pub(super) placement: VoiceGlowPlacement,
    pub(super) theme: VoiceGlowThemePalette,
    pub(super) sample: VoiceSample,
}

/// A finished frame: straight BGRA over the bar's lower part.
pub(super) struct VoicePixels {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) size: Size<DevicePixels>,
    pub(super) stride: u32,
    pub(super) bytes: Vec<u8>,
}

impl VoiceFrame {
    /// Draws into `bytes`, reusing its capacity. `None` when nothing fits.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a bar is a few thousand pixels across"
    )]
    pub(super) fn draw(&self, mut bytes: Vec<u8>) -> Option<VoicePixels> {
        let bounds = self.placement.bounds;
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let scale = self.placement.scale * RESOLUTION;
        if width <= 0.0 || height <= 0.0 || scale <= 0.0 {
            return None;
        }
        let shape = Shape::new(width, height, &self.theme, self.sample);
        // The light never reaches higher than its masks.
        let reach = shape.reach().min(height);
        let columns = (width * scale).round().max(1.0) as usize;
        let rows = (reach * scale).round().max(1.0) as usize;
        let stride = columns.checked_mul(4)?;
        bytes.clear();
        bytes.resize(stride.checked_mul(rows)?, 0);

        let step = (width / columns as f32, reach / rows as f32);
        let top = height - reach;
        let colors = VoiceGlowColors::new(&self.theme);
        let painter = Painter::new(shape, self, colors, columns, step.0, scale);
        for (row, line) in bytes.chunks_exact_mut(stride).enumerate() {
            let y = (row as f32 + 0.5).mul_add(step.1, top);
            for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *pixel = painter.pixel(column, (column as f32 + 0.5) * step.0, y);
            }
        }
        Some(VoicePixels {
            bounds: Bounds::new(
                point(bounds.origin.x, bounds.origin.y + px(top)),
                size(bounds.size.width, px(reach)),
            ),
            size: size(
                DevicePixels(i32::try_from(columns).ok()?),
                DevicePixels(i32::try_from(rows).ok()?),
            ),
            stride: u32::try_from(stride).ok()?,
            bytes,
        })
    }
}

/// The values the compositor's expressions derive, in the bar's DIPs.
#[derive(Clone, Copy)]
struct Shape {
    width: f32,
    height: f32,
    sx: f32,
    sy: f32,
    level: f32,
    effective: f32,
    glow: f32,
    /// Growth with the level, across and up.
    across: f32,
    up: f32,
    lift: f32,
    split: f32,
    /// Each lobe's place on the flow and its height.
    lobes: [(f32, f32); LOBES],
}

impl Shape {
    fn new(width: f32, height: f32, theme: &VoiceGlowThemePalette, sample: VoiceSample) -> Self {
        let level = sample.level;
        let effective = (1.0 - level).mul_add(t::IDLE * sample.breathe, level);
        let mut waves = [1.0; 3];
        for (wave, ((cycles, depth), phase)) in waves.iter_mut().skip(1).zip(
            t::WOBBLE_CYCLES
                .into_iter()
                .zip(t::WOBBLE_DEPTH)
                .zip(t::WOBBLE_PHASE),
        ) {
            let angle = sample.clock.mul_add(TAU * cycles, phase);
            *wave = depth.mul_add(angle.sin(), 1.0 - depth);
        }
        let half = t::FLOW_SPAN / 2.0;
        let mut lobes = [(0.0, 0.0); LOBES];
        for (lobe, (x, wobble)) in lobes
            .iter_mut()
            .zip(t::LOBE_X.into_iter().zip(t::LOBE_BAND))
        {
            let place = x
                .mul_add(t::LOBE_SPACING, half + sample.flow)
                .rem_euclid(t::FLOW_SPAN)
                - half;
            let wave = waves.get(wobble).copied().unwrap_or(1.0);
            let envelope = (1.0 - (place / (half + t::ENVELOPE_MARGIN)).powi(2)).max(0.0);
            let lift = (t::BAND_LIFT_GAIN * level).mul_add(wave, t::BAND_LIFT_BASE);
            *lobe = (place, lift * envelope);
        }
        Self {
            width,
            height,
            sx: width / t::REFERENCE_WIDTH,
            sy: (height / t::REFERENCE_HEIGHT).min(1.0),
            level,
            effective,
            glow: (1.0 - t::GLOW_FLOOR).mul_add(effective, t::GLOW_FLOOR),
            across: theme.spread.mul_add(effective, t::WIDTH_FLOOR),
            up: theme.reach.mul_add(effective, t::HEIGHT_FLOOR),
            lift: t::BEND * effective,
            split: band::ABERRATION * band::SPLIT_GAIN.mul_add(level, band::SPLIT_FLOOR),
            lobes,
        }
    }

    fn reach(&self) -> f32 {
        let mask = inner::MASK_HEIGHT.max(bloom::MASK_HEIGHT) * t::RANGE_HEIGHT;
        mask.mul_add(self.up, self.lift).max(t::REFERENCE_HEIGHT) * self.sy
    }
}

/// An ellipse with a gradient from its centre outwards.
#[derive(Clone, Copy, Default)]
struct Ellipse {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
}

impl Ellipse {
    fn distance(&self, x: f32, y: f32) -> f32 {
        ((x - self.x) / self.rx).hypot((y - self.y) / self.ry)
    }
}

/// A premultiplied colour.
#[derive(Clone, Copy, Default)]
struct Premultiplied {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Premultiplied {
    fn paint(&mut self, color: Rgba, alpha: f32) {
        self.stack(Self {
            r: color.r * alpha,
            g: color.g * alpha,
            b: color.b * alpha,
            a: alpha,
        });
    }

    fn stack(&mut self, top: Self) {
        let under = 1.0 - top.a;
        self.r = self.r.mul_add(under, top.r);
        self.g = self.g.mul_add(under, top.g);
        self.b = self.b.mul_add(under, top.b);
        self.a = self.a.mul_add(under, top.a);
    }

    fn faded(self, opacity: f32) -> Self {
        Self {
            r: self.r * opacity,
            g: self.g * opacity,
            b: self.b * opacity,
            a: self.a * opacity,
        }
    }
}

struct SoftLayer {
    opacity: f32,
    mask: Ellipse,
    lobes: [Ellipse; LOBES],
}

/// One fringe's ridge at each column: its height, the slope correction that
/// turns a vertical distance into a perpendicular one, and its end fade.
struct Fringe {
    columns: Vec<(f32, f32, f32)>,
    ridge: [f32; PROFILE],
    halo: [f32; PROFILE],
}

struct Painter {
    shape: Shape,
    colors: VoiceGlowColors,
    bloom_alpha: f32,
    core_positions: [f32; 3],
    core_opacity: [f32; 3],
    radius: f32,
    /// Raster pixels per DIP.
    scale: f32,
    opacity: f32,
    inner: SoftLayer,
    bloom: SoftLayer,
    edge_opacity: f32,
    edge: [(Ellipse, f32); LOBES],
    core: Ellipse,
    band_opacity: f32,
    fringes: [Fringe; FRINGES],
}

impl Painter {
    fn new(
        shape: Shape,
        frame: &VoiceFrame,
        colors: VoiceGlowColors,
        columns: usize,
        step: f32,
        scale: f32,
    ) -> Self {
        let theme = &frame.theme;
        let lit = shape.glow * theme.strength;
        Self {
            colors,
            bloom_alpha: theme.bloom_alpha,
            core_positions: theme.core_positions,
            core_opacity: theme.core_opacity,
            radius: f32::from(frame.placement.radius)
                .min(shape.width * 0.5)
                .min(shape.height * 0.5),
            scale,
            opacity: frame.sample.opacity,
            inner: soft_layer(
                &shape,
                (inner::WIDTH, inner::HEIGHT, 1.0),
                (inner::MASK_HALF_WIDTH, inner::MASK_HEIGHT),
                lit * theme.inner_opacity,
            ),
            bloom: soft_layer(
                &shape,
                (bloom::WIDTH, bloom::HEIGHT, bloom::RADIUS_GROWTH),
                (bloom::MASK_HALF_WIDTH, bloom::MASK_HEIGHT),
                lit * theme.bloom_opacity,
            ),
            edge_opacity: (lit * theme.stroke_opacity).min(1.0),
            edge: edge_lobes(&shape),
            core: Ellipse {
                x: shape.width / 2.0,
                y: stroke::OFFSET_Y.mul_add(shape.sy, shape.height),
                rx: theme.core_width * shape.across * shape.sx,
                ry: theme.core_height * shape.up * shape.sy,
            },
            band_opacity: theme.strength
                * (band::ALPHA_GAIN * theme.band_strength * shape.effective).min(1.0),
            fringes: fringes(&shape, theme.band_base, columns, step),
            shape,
        }
    }

    fn pixel(&self, column: usize, x: f32, y: f32) -> [u8; 4] {
        // Signed distance to the bar's rounded edge, negative inside.
        let qx = (x - self.shape.width * 0.5).abs() - self.shape.width * 0.5 + self.radius;
        let qy = (y - self.shape.height * 0.5).abs() - self.shape.height * 0.5 + self.radius;
        let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - self.radius;
        let clip = distance.mul_add(-self.scale, 0.5).clamp(0.0, 1.0) * self.opacity;
        if clip <= 0.0 {
            return [0; 4];
        }

        let mut out = self.soft(
            &self.inner,
            (&t::LOBE_FADE_POSITIONS, &t::LOBE_FADE_OPACITY),
            (&inner::MASK_POSITIONS, &inner::MASK_OPACITY),
            inner::ALPHA,
            x,
            y,
        );
        let half_line = stroke::LINE_WIDTH * 0.5;
        let line = (half_line.mul_add(self.scale, 0.5) - (distance + half_line).abs() * self.scale)
            .clamp(0.0, 1.0);
        if line > 0.0 {
            out.stack(self.edge(line, x, y));
        }
        out.stack(self.soft(
            &self.bloom,
            (&bloom::FALLOFF_POSITIONS, &bloom::FALLOFF_OPACITY),
            (&bloom::MASK_POSITIONS, &bloom::MASK_OPACITY),
            self.bloom_alpha,
            x,
            y,
        ));
        out.stack(self.band(column, y));

        if out.a <= 0.0 {
            return [0; 4];
        }
        [
            to_byte(out.b / out.a),
            to_byte(out.g / out.a),
            to_byte(out.r / out.a),
            to_byte(out.a * clip),
        ]
    }

    fn soft(
        &self,
        layer: &SoftLayer,
        (positions, opacity): (&[f32], &[f32]),
        (mask_positions, mask_opacity): (&[f32], &[f32]),
        alpha: f32,
        x: f32,
        y: f32,
    ) -> Premultiplied {
        let mut group = Premultiplied::default();
        let mask = gradient(mask_positions, mask_opacity, layer.mask.distance(x, y)) * alpha;
        if mask > 0.0 {
            // The first lobe is on top.
            for (lobe, color) in layer.lobes.iter().zip(self.colors.lobes).rev() {
                group.paint(
                    color,
                    gradient(positions, opacity, lobe.distance(x, y)) * mask,
                );
            }
        }
        group.faded(layer.opacity)
    }

    fn edge(&self, line: f32, x: f32, y: f32) -> Premultiplied {
        let mut group = Premultiplied::default();
        for ((lobe, dim), color) in self.edge.iter().zip(self.colors.lobes).rev() {
            let light = gradient(
                &t::LOBE_FADE_POSITIONS,
                &t::LOBE_FADE_OPACITY,
                lobe.distance(x, y),
            );
            group.paint(color, light * dim * line);
        }
        let core = gradient(
            &self.core_positions,
            &self.core_opacity,
            self.core.distance(x, y),
        );
        group.paint(self.colors.core, core * line);
        group.faded(self.edge_opacity)
    }

    fn band(&self, column: usize, y: f32) -> Premultiplied {
        let mut shadow = 0.0_f32;
        let mut ridges = Premultiplied::default();
        for (fringe, color) in self.fringes.iter().zip(self.colors.band) {
            let Some(&(ridge, slope, fade)) = fringe.columns.get(column) else {
                continue;
            };
            if fade <= 0.0 {
                continue;
            }
            let distance = (y - ridge).abs() * slope;
            ridges.paint(color, profile(&fringe.ridge, distance) * fade);
            let cast = profile(&fringe.halo, distance) * fade;
            shadow = (1.0 - shadow).mul_add(cast, shadow);
        }
        let mut group = Premultiplied::default();
        group.paint(self.colors.halo(), shadow * band::HALO_OPACITY);
        group.stack(ridges);
        group.faded(self.band_opacity)
    }
}

fn soft_layer(
    shape: &Shape,
    (width, height, growth): (f32, f32, f32),
    (mask_half_width, mask_height): (f32, f32),
    opacity: f32,
) -> SoftLayer {
    let mut lobes = [Ellipse::default(); LOBES];
    let sizes = t::LOBE_WIDTH.into_iter().zip(t::LOBE_HEIGHT);
    for ((lobe, (place, lift)), (rx, ry)) in lobes.iter_mut().zip(shape.lobes).zip(sizes) {
        let rx = (rx * t::GLOW_WIDTH * width).round() * growth;
        let ry = (ry * t::GLOW_HEIGHT * height).round() * growth;
        *lobe = Ellipse {
            x: (place * shape.across).mul_add(shape.sx, shape.width / 2.0),
            y: shape.height,
            rx: rx * shape.across * shape.sx,
            ry: (ry * shape.up * lift).max(0.01) * shape.sy,
        };
    }
    SoftLayer {
        opacity: opacity.min(1.0),
        mask: Ellipse {
            x: shape.width / 2.0,
            y: shape.height,
            rx: mask_half_width * t::RANGE_WIDTH * shape.across * shape.sx,
            ry: (mask_height * t::RANGE_HEIGHT).mul_add(shape.up, shape.lift) * shape.sy,
        },
        lobes,
    }
}

/// The lobes on the edge line, each with the range mask's value at its place.
fn edge_lobes(shape: &Shape) -> [(Ellipse, f32); LOBES] {
    let mut lobes = [(Ellipse::default(), 0.0); LOBES];
    let sizes = t::LOBE_WIDTH.into_iter().zip(t::LOBE_HEIGHT);
    for ((lobe, (place, lift)), (rx, ry)) in lobes.iter_mut().zip(shape.lobes).zip(sizes) {
        let d = place.abs() / (stroke::MASK_HALF_WIDTH * t::RANGE_WIDTH);
        let dim = if d <= stroke::MASK_MID {
            1.0 - 0.5 * d / stroke::MASK_MID
        } else {
            (0.5 * (1.0 - d) / (1.0 - stroke::MASK_MID)).max(0.0)
        };
        let ellipse = Ellipse {
            x: (place * shape.across).mul_add(shape.sx, shape.width / 2.0),
            y: stroke::OFFSET_Y.mul_add(shape.sy, shape.height),
            rx: (rx * t::GLOW_WIDTH).round() * shape.across * shape.sx,
            ry: ((ry * t::GLOW_HEIGHT).round() * shape.up * lift * shape.sy).max(0.01),
        };
        *lobe = (ellipse, dim);
    }
    lobes
}

fn fringes(shape: &Shape, base_alpha: f32, columns: usize, step: f32) -> [Fringe; FRINGES] {
    let half_width = t::CEILING_HALF_WIDTH * t::RANGE_WIDTH * shape.across * shape.sx;
    let ceiling = (t::CEILING_HEIGHT * t::RANGE_HEIGHT).mul_add(shape.up, shape.lift);
    let apex = (ceiling * band::POSITION * shape.sy)
        .min(shape.height * band::APEX_CAP)
        .max(0.5);
    let base = band::OFFSET.mul_add(-shape.sy, shape.height);
    let thickness = band::THICKNESS_UNIT
        * band::WIDTH
        * band::LEVEL_THICKENING.mul_add(shape.level, 1.0)
        * shape.sy;
    let blur = band::BLUR * shape.sy;
    let halo_blur = blur.hypot(HALO_SIGMA * shape.sy);
    let mut each = band::FRINGE_SPLIT.into_iter().zip(band::FRINGE_OPACITY);
    std::array::from_fn(|_| {
        let (split, opacity) = each.next().unwrap_or_default();
        let center =
            (split * band::SPLIT_GAIN_X * shape.split).mul_add(shape.sy, shape.width / 2.0);
        let drop = split * band::SPLIT_GAIN_Y.mul_add(shape.split, band::SPLIT_BASE_Y) * shape.sy;
        let ridge = |x: f32| (base - drop) - apex * voice_bell((x - center) / half_width);
        #[expect(
            clippy::cast_precision_loss,
            reason = "a bar is a few thousand pixels across"
        )]
        let at = |column: usize| {
            let x = (column as f32 + 0.5) * step;
            let along = (x - center) / half_width;
            if along.abs() >= 1.0 {
                return (0.0, 1.0, 0.0);
            }
            let slope = (ridge(x + 0.5) - ridge(x - 0.5)).abs();
            let from_end = (1.0 - along.abs()) * 0.5;
            (
                ridge(x),
                slope.hypot(1.0).recip(),
                (from_end / band::FADE_STOP).min(1.0),
            )
        };
        Fringe {
            columns: (0..columns).map(at).collect(),
            ridge: ridge_profile(thickness, blur, opacity * base_alpha),
            halo: ridge_profile(thickness, halo_blur, opacity * base_alpha),
        }
    })
}

/// Opacity of the blurred, stacked strokes by distance from the ridge.
fn ridge_profile(thickness: f32, sigma: f32, alpha: f32) -> [f32; PROFILE] {
    let mut table = [0.0; PROFILE];
    let mut distance = 0.0;
    for entry in &mut table {
        let mut clear = 1.0;
        for (width, opacity) in band::RAMP_WIDTH.into_iter().zip(band::RAMP_OPACITY) {
            let half = thickness * width * 0.5;
            let spread = sigma.max(0.01) * SQRT_2;
            let cover = 0.5 * (erf((distance + half) / spread) - erf((distance - half) / spread));
            clear *= 1.0 - opacity * alpha * cover;
        }
        *entry = 1.0 - clear;
        distance += PROFILE_STEP.recip();
    }
    table
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a nonnegative distance selects a table entry"
)]
fn profile(table: &[f32; PROFILE], distance: f32) -> f32 {
    let at = distance * PROFILE_STEP;
    let index = at as usize;
    let Some(&[before, after]) = table.get(index..).and_then(<[f32]>::first_chunk) else {
        return 0.0;
    };
    (after - before).mul_add(at.fract(), before)
}

/// Abramowitz and Stegun 7.1.27, to within 0.0005.
fn erf(x: f32) -> f32 {
    let a = x.abs();
    let series = 0.078_108_f32
        .mul_add(a, 0.000_972)
        .mul_add(a, 0.230_389)
        .mul_add(a, 0.278_393)
        .mul_add(a, 1.0);
    (1.0 - series.powi(-4)).copysign(x)
}

fn gradient(positions: &[f32], opacity: &[f32], at: f32) -> f32 {
    let mut previous: Option<(f32, f32)> = None;
    for (&end, &after) in positions.iter().zip(opacity) {
        if at <= end {
            return previous.map_or(after, |(start, before)| {
                (after - before).mul_add((at - start) / (end - start), before)
            });
        }
        previous = Some((end, after));
    }
    previous.map_or(0.0, |(_, last)| last)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded unit value in the byte range"
)]
fn to_byte(channel: f32) -> u8 {
    (255.0 * channel.clamp(0.0, 1.0)).round() as u8
}

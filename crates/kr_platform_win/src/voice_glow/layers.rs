//! The light's layers, bottom to top: inner light, edge stroke, bloom and
//! band. Expressions derive every shape from five animated scalars, so the
//! compositor runs the light without this process drawing a frame.

use std::f32::consts::TAU;

use kr_ui::{
    tokens::{
        search::VoiceGlowThemePalette,
        voice_glow::{self as t, FRINGES, LOBES, band, bloom, inner, stroke},
    },
    voice_glow::VoiceGlowColors,
};
use windows::{
    Foundation::Numerics::{Vector2, Vector3},
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionColorGradientStop, CompositionDropShadowSourcePolicy,
            CompositionEffectSourceParameter, CompositionGeometry, CompositionGradientBrush,
            CompositionMappingMode, CompositionObject, CompositionPropertySet,
            CompositionRadialGradientBrush, CompositionRoundedRectangleGeometry,
            CompositionStretch, CompositionStrokeCap, CompositionStrokeLineJoin, Compositor,
            ContainerVisual, DropShadow, LayerVisual, ShapeVisual,
        },
    },
    core::{HSTRING, Interface, Result, h},
};

use super::effect::{bell_path, gaussian_blur};

/// The animated scalars, in the order the loops start.
pub(super) const INPUTS: [&str; 5] = ["Breathe", "Clock", "Phase", "Level", "Surge"];

/// Horizontal fit, and vertical fit that never stretches.
const SX: &str = "(host.Size.X / 450)";
const SY: &str = "Min(host.Size.Y / 84, 1)";
const _: () = assert!(
    t::REFERENCE_WIDTH.to_bits() == 450.0_f32.to_bits()
        && t::REFERENCE_HEIGHT.to_bits() == 84.0_f32.to_bits(),
    "the fit expressions spell out the reference size"
);

#[derive(Clone, Copy)]
enum Slot {
    Lobe(usize),
    Fringe(usize),
}

#[derive(Clone, Copy)]
enum Role {
    Plain,
    Bloom,
    Band,
}

struct Tint {
    stop: CompositionColorGradientStop,
    slot: Slot,
    role: Role,
    alpha: f32,
}

pub(super) struct Layers {
    pub(super) metrics: CompositionPropertySet,
    tints: Vec<Tint>,
    core_stops: [CompositionColorGradientStop; 3],
    halo: DropShadow,
    ring: CompositionRoundedRectangleGeometry,
}

/// Binds expressions to the bar (`host`), the inputs and theme (`m`), and the
/// values derived per frame (`f`) and per shape (`g`).
struct Binder {
    compositor: Compositor,
    host: CompositionObject,
    metrics: CompositionPropertySet,
    frame: CompositionPropertySet,
    shape: CompositionPropertySet,
}

impl Binder {
    fn bind(&self, target: &impl Interface, property: &HSTRING, text: &str) -> Result<()> {
        let expression = self
            .compositor
            .CreateExpressionAnimationWithExpression(&HSTRING::from(text))?;
        expression.SetReferenceParameter(h!("host"), &self.host)?;
        expression.SetReferenceParameter(h!("m"), &self.metrics)?;
        expression.SetReferenceParameter(h!("f"), &self.frame)?;
        expression.SetReferenceParameter(h!("g"), &self.shape)?;
        target
            .cast::<CompositionObject>()?
            .StartAnimation(property, &expression)
    }

    fn derive(&self, set: &CompositionPropertySet, name: &str, text: &str) -> Result<()> {
        let name = HSTRING::from(name);
        set.InsertScalar(&name, 0.0)?;
        self.bind(set, &name, text)
    }

    /// The voice: the level with the idle breath folded in, the fringes'
    /// split, the wobbles, and each lobe's place on the flow.
    fn derive_frame(&self) -> Result<()> {
        let frame = &self.frame;
        self.derive(
            frame,
            "Eff",
            &format!("m.Level + (1 - m.Level) * {} * m.Breathe", num(t::IDLE)),
        )?;
        self.derive(
            frame,
            "Split",
            &format!(
                "{} * ({} + {} * m.Level)",
                num(band::ABERRATION),
                num(band::SPLIT_FLOOR),
                num(band::SPLIT_GAIN)
            ),
        )?;
        let waves = t::WOBBLE_CYCLES
            .into_iter()
            .zip(t::WOBBLE_DEPTH)
            .zip(t::WOBBLE_PHASE);
        for (index, ((cycles, depth), phase)) in waves.enumerate() {
            self.derive(
                frame,
                &format!("Wave{}", index + 1),
                &format!(
                    "{} + {} * Sin(m.Clock * {} + {})",
                    num(1.0 - depth),
                    num(depth),
                    num(TAU * cycles),
                    num(phase)
                ),
            )?;
        }
        let half = t::FLOW_SPAN / 2.0;
        for (index, x) in t::LOBE_X.into_iter().enumerate() {
            self.derive(
                frame,
                &format!("X{index}"),
                &format!(
                    "Mod({} + m.Phase + m.Surge, {}) - {}",
                    num(x * t::LOBE_SPACING + half),
                    num(t::FLOW_SPAN),
                    num(half)
                ),
            )?;
        }
        Ok(())
    }

    fn derive_shape(&self) -> Result<()> {
        let shape = &self.shape;
        for (name, text) in [
            (
                "Glow",
                format!(
                    "{} + {} * f.Eff",
                    num(t::GLOW_FLOOR),
                    num(1.0 - t::GLOW_FLOOR)
                ),
            ),
            ("H", format!("{} + m.Reach * f.Eff", num(t::HEIGHT_FLOOR))),
            ("W", format!("{} + m.Spread * f.Eff", num(t::WIDTH_FLOOR))),
            ("Lift", format!("{} * f.Eff", num(t::BEND))),
        ] {
            self.derive(shape, name, &text)?;
        }
        // Each lobe's wobble lifts it. It fades out at the wrap, so a lobe
        // never jumps sides.
        for (index, wobble) in t::LOBE_BAND.into_iter().enumerate() {
            let wave = if wobble > 0 {
                format!(" * f.Wave{wobble}")
            } else {
                String::new()
            };
            let text = format!(
                "({} + {} * m.Level{wave}) * Max(0, 1 - Square(f.X{index} / {}))",
                num(t::BAND_LIFT_BASE),
                num(t::BAND_LIFT_GAIN),
                num(t::FLOW_SPAN / 2.0 + t::ENVELOPE_MARGIN)
            );
            self.derive(shape, &format!("L{index}"), &text)?;
        }
        Ok(())
    }
}

impl Layers {
    pub(super) fn new(root: &ContainerVisual) -> Result<Self> {
        let compositor = root.Compositor()?;
        let metrics = compositor.CreatePropertySet()?;
        for name in INPUTS.into_iter().chain([
            "Reach",
            "Spread",
            "Strength",
            "InnerOpacity",
            "StrokeOpacity",
            "BloomOpacity",
            "BandStrength",
            "CoreWidth",
            "CoreHeight",
        ]) {
            metrics.InsertScalar(&HSTRING::from(name), 0.0)?;
        }
        let binder = Binder {
            host: root.cast()?,
            metrics: metrics.clone(),
            frame: compositor.CreatePropertySet()?,
            shape: compositor.CreatePropertySet()?,
            compositor,
        };
        binder.derive_frame()?;
        binder.derive_shape()?;

        let mut tints = Vec::new();
        let depth = depth();
        let inner_light = soft(
            &binder,
            &mut tints,
            depth,
            &Soft {
                positions: &t::LOBE_FADE_POSITIONS,
                opacity: &t::LOBE_FADE_OPACITY,
                role: Role::Plain,
                alpha: inner::ALPHA,
                width: inner::WIDTH,
                height: inner::HEIGHT,
                growth: 1.0,
                mask_positions: &inner::MASK_POSITIONS,
                mask_opacity: &inner::MASK_OPACITY,
                mask_half_width: inner::MASK_HALF_WIDTH,
                mask_height: inner::MASK_HEIGHT,
                strength: "InnerOpacity",
            },
        )?;
        let (edge, ring, core_stops) = edge_stroke(&binder, &mut tints)?;
        let bloom_light = soft(
            &binder,
            &mut tints,
            depth,
            &Soft {
                positions: &bloom::FALLOFF_POSITIONS,
                opacity: &bloom::FALLOFF_OPACITY,
                role: Role::Bloom,
                alpha: 1.0,
                width: bloom::WIDTH,
                height: bloom::HEIGHT,
                growth: bloom::RADIUS_GROWTH,
                mask_positions: &bloom::MASK_POSITIONS,
                mask_opacity: &bloom::MASK_OPACITY,
                mask_half_width: bloom::MASK_HALF_WIDTH,
                mask_height: bloom::MASK_HEIGHT,
                strength: "BloomOpacity",
            },
        )?;
        let (ridge_band, halo) = band_layer(&binder, &mut tints)?;

        let children = root.Children()?;
        children.InsertAtTop(&inner_light)?;
        children.InsertAtTop(&edge)?;
        children.InsertAtTop(&bloom_light)?;
        children.InsertAtTop(&ridge_band)?;
        Ok(Self {
            metrics,
            tints,
            core_stops,
            halo,
            ring,
        })
    }

    pub(super) fn recolor(&self, theme: &VoiceGlowThemePalette) -> Result<()> {
        let colors = VoiceGlowColors::new(theme);
        for tint in &self.tints {
            let color = match tint.slot {
                Slot::Lobe(index) => colors.lobes.get(index),
                Slot::Fringe(index) => colors.band.get(index),
            };
            let Some(&color) = color else { continue };
            let strength = match tint.role {
                Role::Plain => 1.0,
                Role::Bloom => theme.bloom_alpha,
                Role::Band => theme.band_base,
            };
            tint.stop
                .SetColor(native_color(color, tint.alpha * strength))?;
        }
        for ((stop, at), opacity) in self
            .core_stops
            .iter()
            .zip(theme.core_positions)
            .zip(theme.core_opacity)
        {
            stop.SetOffset(at)?;
            stop.SetColor(native_color(colors.core, opacity))?;
        }
        self.halo.SetColor(native_color(colors.halo(), 1.0))?;
        for (name, value) in [
            (h!("Reach"), theme.reach),
            (h!("Spread"), theme.spread),
            (h!("Strength"), theme.strength),
            (h!("InnerOpacity"), theme.inner_opacity),
            (h!("StrokeOpacity"), theme.stroke_opacity),
            (h!("BloomOpacity"), theme.bloom_opacity),
            (h!("BandStrength"), theme.band_strength),
            (h!("CoreWidth"), theme.core_width),
            (h!("CoreHeight"), theme.core_height),
        ] {
            self.metrics.InsertScalar(name, value)?;
        }
        Ok(())
    }

    /// Corner radii can't follow an expression.
    pub(super) fn set_radius(&self, radius: f32) -> Result<()> {
        let radius = (radius - stroke::LINE_WIDTH / 2.0).max(0.0);
        self.ring.SetCornerRadius(Vector2::new(radius, radius))
    }
}

/// Height of the soft layers' box: as tall as their masks reach at full
/// voice, so its top edge never cuts the light on a taller bar.
fn depth() -> f32 {
    let reach = VoiceGlowThemePalette::DARK
        .reach
        .max(VoiceGlowThemePalette::LIGHT.reach);
    let mask = inner::MASK_HEIGHT.max(bloom::MASK_HEIGHT) * t::RANGE_HEIGHT;
    (mask * (t::HEIGHT_FLOOR + reach) + t::BEND)
        .ceil()
        .max(t::REFERENCE_HEIGHT)
}

struct Soft<'a> {
    positions: &'a [f32],
    opacity: &'a [f32],
    role: Role,
    alpha: f32,
    width: f32,
    height: f32,
    growth: f32,
    mask_positions: &'a [f32],
    mask_opacity: &'a [f32],
    mask_half_width: f32,
    mask_height: f32,
    strength: &'a str,
}

/// Each lobe as an elliptical gradient on the edge, masked to an ellipse that
/// grows with the level. Drawn in reference pixels and scaled to the bar.
fn soft(
    binder: &Binder,
    tints: &mut Vec<Tint>,
    depth: f32,
    layer: &Soft<'_>,
) -> Result<ContainerVisual> {
    let compositor = &binder.compositor;
    let center = num(t::REFERENCE_WIDTH / 2.0);
    let depth_text = num(depth);

    let mask = radial(compositor)?;
    for (at, opacity) in layer.mask_positions.iter().zip(layer.mask_opacity) {
        mask.ColorStops()?
            .Append(&compositor.CreateColorGradientStopWithOffsetAndColor(
                *at,
                native_color(gpui::white().into(), *opacity),
            )?)?;
    }
    binder.bind(
        &mask,
        h!("EllipseCenter"),
        &format!("Vector2({center}, {depth_text})"),
    )?;
    binder.bind(
        &mask,
        h!("EllipseRadius"),
        &format!(
            "Vector2({} * g.W, {} * g.H + g.Lift)",
            num(layer.mask_half_width * t::RANGE_WIDTH),
            num(layer.mask_height * t::RANGE_HEIGHT)
        ),
    )?;

    let visual = compositor.CreateContainerVisual()?;
    visual.SetSize(Vector2::new(t::REFERENCE_WIDTH, depth))?;
    binder.bind(&visual, h!("Scale"), &format!("Vector3({SX}, {SY}, 1)"))?;
    binder.bind(
        &visual,
        h!("Offset"),
        &format!("Vector3(0, host.Size.Y - {depth_text} * {SY}, 0)"),
    )?;
    binder.bind(
        &visual,
        h!("Opacity"),
        &format!("Min(1, g.Glow * m.Strength * m.{})", layer.strength),
    )?;
    // The first lobe is on top.
    for (index, (width, height)) in lobes().rev() {
        let rx = (width * layer.width).round() * layer.growth;
        let ry = (height * layer.height).round() * layer.growth;
        let gradient = radial(compositor)?;
        tint(
            compositor,
            tints,
            &gradient.cast()?,
            (layer.positions, layer.opacity),
            Slot::Lobe(index),
            layer.role,
            layer.alpha,
        )?;
        binder.bind(
            &gradient,
            h!("EllipseCenter"),
            &format!("Vector2({center} + f.X{index} * g.W, {depth_text})"),
        )?;
        binder.bind(
            &gradient,
            h!("EllipseRadius"),
            &format!(
                "Vector2({} * g.W, Max(0.01, {} * g.H * g.L{index}))",
                num(rx),
                num(ry)
            ),
        )?;
        let brush = compositor.CreateMaskBrush()?;
        brush.SetSource(&gradient)?;
        brush.SetMask(&mask)?;
        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        sprite.SetBrush(&brush)?;
        visual.Children()?.InsertAtTop(&sprite)?;
    }
    Ok(visual)
}

type EdgeStroke = (
    ContainerVisual,
    CompositionRoundedRectangleGeometry,
    [CompositionColorGradientStop; 3],
);

/// The lobes painted into the bar's edge line. Each lobe's line dims with the
/// range mask at its place on the edge, which is one opacity per line.
fn edge_stroke(binder: &Binder, tints: &mut Vec<Tint>) -> Result<EdgeStroke> {
    let compositor = &binder.compositor;
    let root = compositor.CreateContainerVisual()?;
    root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    binder.bind(
        &root,
        h!("Opacity"),
        "Min(1, g.Glow * m.Strength * m.StrokeOpacity)",
    )?;
    let inset = stroke::LINE_WIDTH / 2.0;
    let ring = compositor.CreateRoundedRectangleGeometry()?;
    ring.SetOffset(Vector2::new(inset, inset))?;
    let shrink = num(2.0 * inset);
    binder.bind(
        &ring,
        h!("Size"),
        &format!("Vector2(Max(0, host.Size.X - {shrink}), Max(0, host.Size.Y - {shrink}))"),
    )?;
    let geometry: CompositionGeometry = ring.cast()?;
    let line = |brush: &CompositionRadialGradientBrush| -> Result<ShapeVisual> {
        let visual = compositor.CreateShapeVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let edge = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
        edge.SetStrokeThickness(stroke::LINE_WIDTH)?;
        edge.SetStrokeBrush(brush)?;
        visual.Shapes()?.Append(&edge)?;
        root.Children()?.InsertAtTop(&visual)?;
        Ok(visual)
    };
    let edge_y = format!("host.Size.Y + {} * {SY}", num(stroke::OFFSET_Y));
    let mid = stroke::MASK_MID;
    for (index, (rx, ry)) in lobes().rev() {
        let gradient = radial(compositor)?;
        tint(
            compositor,
            tints,
            &gradient.cast()?,
            (&t::LOBE_FADE_POSITIONS, &t::LOBE_FADE_OPACITY),
            Slot::Lobe(index),
            Role::Plain,
            1.0,
        )?;
        binder.bind(
            &gradient,
            h!("EllipseCenter"),
            &format!("Vector2(host.Size.X / 2 + f.X{index} * g.W * {SX}, {edge_y})"),
        )?;
        binder.bind(
            &gradient,
            h!("EllipseRadius"),
            &format!(
                "Vector2({} * g.W * {SX}, Max(0.01, {} * g.H * g.L{index} * {SY}))",
                num(rx.round()),
                num(ry.round())
            ),
        )?;
        let d = format!(
            "(Abs(f.X{index}) / {})",
            num(stroke::MASK_HALF_WIDTH * t::RANGE_WIDTH)
        );
        binder.bind(
            &line(&gradient)?,
            h!("Opacity"),
            &format!(
                "{d} <= {mid} ? 1 - 0.5 * {d} / {mid} : Max(0, 0.5 * (1 - {d}) / {rest})",
                mid = num(mid),
                rest = num(1.0 - mid)
            ),
        )?;
    }
    // The hot core at the centre of the edge, above the lobes.
    let core = radial(compositor)?;
    let stops = [
        compositor.CreateColorGradientStop()?,
        compositor.CreateColorGradientStop()?,
        compositor.CreateColorGradientStop()?,
    ];
    for stop in &stops {
        core.ColorStops()?.Append(stop)?;
    }
    binder.bind(
        &core,
        h!("EllipseCenter"),
        &format!("Vector2(host.Size.X / 2, {edge_y})"),
    )?;
    binder.bind(
        &core,
        h!("EllipseRadius"),
        &format!("Vector2(m.CoreWidth * g.W * {SX}, m.CoreHeight * g.H * {SY})"),
    )?;
    line(&core)?;
    Ok((root, ring, stops))
}

/// The bell scaled to the glow's ceiling, its fringes split with the level.
/// Strokes stack in shrinking widths and blur together. Unblurred, they read
/// as bands of solid colour. The layer's shadow is the halo.
fn band_layer(binder: &Binder, tints: &mut Vec<Tint>) -> Result<(LayerVisual, DropShadow)> {
    let compositor = &binder.compositor;
    let layer = compositor.CreateLayerVisual()?;
    layer.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    binder.bind(
        &layer,
        h!("Opacity"),
        &format!(
            "m.Strength * Min(1, {} * m.BandStrength * f.Eff)",
            num(band::ALPHA_GAIN)
        ),
    )?;
    let halo = compositor.CreateDropShadow()?;
    // By default a layer's shadow is a rectangle of the whole layer.
    halo.SetSourcePolicy(CompositionDropShadowSourcePolicy::InheritFromVisualContent)?;
    halo.SetOffset(Vector3::new(0.0, 0.0, 0.0))?;
    halo.SetOpacity(band::HALO_OPACITY)?;
    binder.bind(
        &halo,
        h!("BlurRadius"),
        &format!("{} * {SY}", num(band::HALO_BLUR)),
    )?;
    layer.SetShadow(&halo)?;

    let ridges = ridges(binder, tints)?;
    match blurred(binder, &ridges) {
        Ok(sprite) => layer.Children()?.InsertAtTop(&sprite)?,
        Err(error) => {
            log::warn!("voice glow: the band draws without its blur: {error}");
            // A failed blur may have already taken the ridges.
            if let Ok(parent) = ridges.Parent() {
                parent.Children()?.Remove(&ridges)?;
            }
            layer.Children()?.InsertAtTop(&ridges)?;
        }
    }
    Ok((layer, halo))
}

fn ridges(binder: &Binder, tints: &mut Vec<Tint>) -> Result<ShapeVisual> {
    let compositor = &binder.compositor;
    let ridges = compositor.CreateShapeVisual()?;
    ridges.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    let bell: CompositionGeometry = compositor
        .CreatePathGeometryWithPath(&bell_path()?)?
        .cast()?;
    let scale = format!(
        "Vector2({} * g.W * {SX}, -Max(0.5, Min(host.Size.Y * {}, ({} * g.H + g.Lift) * {} * {SY})))",
        num(t::CEILING_HALF_WIDTH * t::RANGE_WIDTH),
        num(band::APEX_CAP),
        num(t::CEILING_HEIGHT * t::RANGE_HEIGHT),
        num(band::POSITION)
    );
    let base = format!("host.Size.Y - {} * {SY}", num(band::OFFSET));
    let fade = [0.0, band::FADE_STOP, 1.0 - band::FADE_STOP, 1.0];
    let fringes: [(f32, f32); FRINGES] = {
        let mut pairs = band::FRINGE_SPLIT.into_iter().zip(band::FRINGE_OPACITY);
        std::array::from_fn(|_| pairs.next().unwrap_or_default())
    };
    for (fringe, (split, fringe_opacity)) in fringes.into_iter().enumerate() {
        let offset = format!(
            "Vector2(host.Size.X / 2 + {} * f.Split * {SY}, \
             {base} - {} * ({} + {} * f.Split) * {SY})",
            num(split * band::SPLIT_GAIN_X),
            num(split),
            num(band::SPLIT_BASE_Y),
            num(band::SPLIT_GAIN_Y)
        );
        for (width, opacity) in band::RAMP_WIDTH.into_iter().zip(band::RAMP_OPACITY) {
            let brush = compositor.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2::new(0.0, 0.5))?;
            brush.SetEndPoint(Vector2::new(1.0, 0.5))?;
            tint(
                compositor,
                tints,
                &brush.cast()?,
                (&fade, &[0.0, 1.0, 1.0, 0.0]),
                Slot::Fringe(fringe),
                Role::Band,
                fringe_opacity * opacity,
            )?;
            let ridge = compositor.CreateSpriteShapeWithGeometry(&bell)?;
            ridge.SetIsStrokeNonScaling(true)?;
            ridge.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            ridge.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            ridge.SetStrokeLineJoin(CompositionStrokeLineJoin::Round)?;
            ridge.SetStrokeBrush(&brush)?;
            binder.bind(
                &ridge,
                h!("StrokeThickness"),
                &format!(
                    "{} * (1 + {} * m.Level) * {SY}",
                    num(band::THICKNESS_UNIT * band::WIDTH * width),
                    num(band::LEVEL_THICKENING)
                ),
            )?;
            binder.bind(&ridge, h!("Offset"), &offset)?;
            binder.bind(&ridge, h!("Scale"), &scale)?;
            ridges.Shapes()?.Append(&ridge)?;
        }
    }
    Ok(ridges)
}

/// Renders `ridges`, unparented, into a surface the size of the bar that a
/// Gaussian blur draws.
fn blurred(
    binder: &Binder,
    ridges: &ShapeVisual,
) -> Result<windows::UI::Composition::SpriteVisual> {
    let compositor = &binder.compositor;
    let source = compositor.CreateContainerVisual()?;
    binder.bind(&source, h!("Size"), "host.Size")?;
    let surface = compositor.CreateVisualSurface()?;
    surface.SetSourceVisual(&source)?;
    binder.bind(&surface, h!("SourceSize"), "host.Size")?;
    let surface_brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
    surface_brush.SetStretch(CompositionStretch::None)?;
    let effect = gaussian_blur(
        h!("Blur"),
        CompositionEffectSourceParameter::Create(h!("source"))?,
    );
    let animatable =
        windows::Foundation::Collections::IIterable::<HSTRING>::from(vec![HSTRING::from(
            "Blur.BlurAmount",
        )]);
    let brush = compositor
        .CreateEffectFactoryWithProperties(&effect, &animatable)?
        .CreateBrush()?;
    brush.SetSourceParameter(h!("source"), &surface_brush)?;
    binder.bind(
        &brush,
        h!("Blur.BlurAmount"),
        &format!("{} * {SY}", num(band::BLUR)),
    )?;
    let sprite = compositor.CreateSpriteVisual()?;
    sprite.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    let brush: CompositionBrush = brush.cast()?;
    sprite.SetBrush(&brush)?;
    source.Children()?.InsertAtTop(ridges)?;
    Ok(sprite)
}

/// Lobe radii before a layer's own size, with their index.
fn lobes() -> impl DoubleEndedIterator<Item = (usize, (f32, f32))> {
    let mut sizes = [(0.0, 0.0); LOBES];
    for (size, (width, height)) in sizes
        .iter_mut()
        .zip(t::LOBE_WIDTH.into_iter().zip(t::LOBE_HEIGHT))
    {
        *size = (width * t::GLOW_WIDTH, height * t::GLOW_HEIGHT);
    }
    (0..LOBES).zip(sizes)
}

fn radial(compositor: &Compositor) -> Result<CompositionRadialGradientBrush> {
    let brush = compositor.CreateRadialGradientBrush()?;
    brush.SetMappingMode(CompositionMappingMode::Absolute)?;
    Ok(brush)
}

fn tint(
    compositor: &Compositor,
    tints: &mut Vec<Tint>,
    brush: &CompositionGradientBrush,
    (positions, opacity): (&[f32], &[f32]),
    slot: Slot,
    role: Role,
    alpha: f32,
) -> Result<()> {
    for (at, opacity) in positions.iter().zip(opacity) {
        let stop = compositor.CreateColorGradientStop()?;
        stop.SetOffset(*at)?;
        brush.ColorStops()?.Append(&stop)?;
        tints.push(Tint {
            stop,
            slot,
            role,
            alpha: alpha * opacity,
        });
    }
    Ok(())
}

/// Parenthesised, so a sign never merges with an operator.
fn num(value: f32) -> String {
    format!("({value})")
}

fn native_color(color: gpui::Rgba, opacity: f32) -> Color {
    crate::address_composition::native_color(color, opacity)
}

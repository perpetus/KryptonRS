//! Gradient line and its unclipped radial light copies.

use gpui::Rgba;
use kr_ui::{compositor_progress::ProgressVisualSpec, tokens::search::LOADING_PROGRESS};
use windows::{
    Foundation::Numerics::Vector2,
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionColorBrush, CompositionColorGradientStop,
            CompositionMappingMode, Compositor, ContainerVisual, SpriteVisual,
        },
    },
    core::{Interface as _, Result, h},
};

use super::Binder;

const FRONT: &str = "host.Size.X * Clamp(m.Progress, 0, 1)";

pub(super) struct Capsule {
    solid: SpriteVisual,
    solid_brush: CompositionColorBrush,
    fill: SpriteVisual,
    wave: SpriteVisual,
    light: SpriteVisual,
    wave_light: SpriteVisual,
    leading: CompositionColorGradientStop,
    trailing: CompositionColorGradientStop,
    wave_stops: [CompositionColorGradientStop; 3],
}

impl Capsule {
    pub(super) fn new(binder: &Binder, root: &ContainerVisual) -> Result<Self> {
        let compositor = &binder.compositor;
        let tokens = LOADING_PROGRESS;
        let edge = compositor.CreateContainerVisual()?;
        binder.bind(
            &edge,
            h!("Size"),
            &format!("Vector2({FRONT}, Min(host.Size.Y, m.Line))"),
        )?;
        binder.bind(
            &edge,
            h!("Offset"),
            "Vector3(0, Max(0, host.Size.Y - m.Line), 0)",
        )?;
        edge.SetClip(&compositor.CreateInsetClip()?)?;

        let solid_brush = compositor.CreateColorBrush()?;
        let solid = fill_sprite(compositor, &solid_brush.cast()?)?;
        edge.Children()?.InsertAtTop(&solid)?;

        let fill_brush = compositor.CreateLinearGradientBrush()?;
        // A horizontal gradient uses the same interpolation at every Y.
        // Radial copies and the clipped line share its progress-driven end.
        fill_brush.SetMappingMode(CompositionMappingMode::Absolute)?;
        binder.bind(
            &fill_brush,
            h!("EndPoint"),
            &format!("Vector2(Max(m.Line, {FRONT}), 0)"),
        )?;
        let leading = stop(compositor, 0.0, tokens.mask_color, 0.0)?;
        let trailing = stop(compositor, 1.0, tokens.mask_color, 0.0)?;
        fill_brush.ColorStops()?.Append(&leading)?;
        fill_brush.ColorStops()?.Append(&trailing)?;

        let wave_brush = compositor.CreateLinearGradientBrush()?;
        wave_brush.SetMappingMode(CompositionMappingMode::Relative)?;
        let start = "m.WaveStart + m.WaveSpan * m.Wave";
        binder.bind(
            &wave_brush,
            h!("StartPoint"),
            &format!("Vector2({start}, 0.5)"),
        )?;
        binder.bind(
            &wave_brush,
            h!("EndPoint"),
            &format!("Vector2({start} + m.WaveWidth, 0.5)"),
        )?;
        let [left, middle, right] = tokens.wave_gradient_positions;
        let wave_stops = [
            stop(compositor, left, tokens.mask_color, 0.0)?,
            stop(compositor, middle, tokens.mask_color, 0.0)?,
            stop(compositor, right, tokens.mask_color, 0.0)?,
        ];
        for stop in &wave_stops {
            wave_brush.ColorStops()?.Append(stop)?;
        }

        let mask = compositor.CreateRadialGradientBrush()?;
        mask.SetMappingMode(CompositionMappingMode::Absolute)?;
        binder.bind(
            &mask,
            h!("EllipseCenter"),
            &format!("Vector2({FRONT}, host.Size.Y)"),
        )?;
        binder.bind(&mask, h!("EllipseRadius"),
            &format!("Vector2(Max({FRONT} * m.RadiusX, host.Size.Y * m.RadiusY), Max(m.Line, host.Size.Y))"))?;
        for (at, opacity) in tokens
            .mask_gradient_positions
            .into_iter()
            .zip(tokens.mask_gradient_opacity)
        {
            mask.ColorStops()?
                .Append(&stop(compositor, at, tokens.mask_color, opacity)?)?;
        }

        let fill = fill_sprite(compositor, &fill_brush.cast()?)?;
        let wave = fill_sprite(compositor, &wave_brush.cast()?)?;
        fill.SetOpacity(tokens.line_opacity)?;
        wave.SetOpacity(tokens.line_opacity)?;
        edge.Children()?.InsertAtTop(&fill)?;
        edge.Children()?.InsertAtTop(&wave)?;

        let light = masked_sprite(compositor, &fill_brush.cast()?, &mask.cast()?)?;
        let wave_light = masked_sprite(compositor, &wave_brush.cast()?, &mask.cast()?)?;
        root.Children()?.InsertAtTop(&light)?;
        root.Children()?.InsertAtTop(&wave_light)?;
        root.Children()?.InsertAtTop(&edge)?;
        Ok(Self {
            solid,
            solid_brush,
            fill,
            wave,
            light,
            wave_light,
            leading,
            trailing,
            wave_stops,
        })
    }

    pub(super) fn palette(&self, binder: &Binder, spec: ProgressVisualSpec) -> Result<()> {
        self.solid.SetIsVisible(spec.high_contrast)?;
        self.solid_brush.SetColor(native_color(spec.primary, 1.0))?;
        let gradient = !spec.high_contrast;
        self.fill.SetIsVisible(gradient)?;
        self.light.SetIsVisible(gradient)?;
        self.wave.SetIsVisible(gradient && spec.wave.is_some())?;
        self.wave_light
            .SetIsVisible(gradient && spec.wave.is_some())?;

        let leading = binder
            .compositor
            .CreateExpressionAnimationWithExpression(h!(
                "ColorLerp(primary, secondary, Clamp(m.Progress, 0, 1))"
            ))?;
        leading.SetColorParameter(h!("primary"), native_color(spec.primary, 1.0))?;
        leading.SetColorParameter(h!("secondary"), native_color(spec.secondary, 1.0))?;
        leading.SetReferenceParameter(h!("m"), &binder.metrics)?;
        self.leading.StartAnimation(h!("Color"), &leading)?;
        self.trailing.SetColor(native_color(spec.primary, 1.0))?;
        for (stop, alpha) in self
            .wave_stops
            .iter()
            .zip(LOADING_PROGRESS.wave_gradient_opacity)
        {
            stop.SetColor(native_color(spec.foreground, alpha))?;
        }
        Ok(())
    }
}

fn fill_sprite(compositor: &Compositor, brush: &CompositionBrush) -> Result<SpriteVisual> {
    let sprite = compositor.CreateSpriteVisual()?;
    sprite.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    sprite.SetIsHitTestVisible(false)?;
    sprite.SetBrush(brush)?;
    Ok(sprite)
}

fn masked_sprite(
    compositor: &Compositor,
    source: &CompositionBrush,
    mask: &CompositionBrush,
) -> Result<SpriteVisual> {
    let brush = compositor.CreateMaskBrush()?;
    brush.SetSource(source)?;
    brush.SetMask(mask)?;
    fill_sprite(compositor, &brush.cast()?)
}

pub(super) fn stop(
    compositor: &Compositor,
    at: f32,
    color: Rgba,
    opacity: f32,
) -> Result<CompositionColorGradientStop> {
    compositor.CreateColorGradientStopWithOffsetAndColor(at, native_color(color, opacity))
}

pub(super) fn native_color(color: Rgba, opacity: f32) -> Color {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Composition color channels are clamped to a byte"
    )]
    fn channel(value: f32) -> u8 {
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    }
    Color {
        A: channel(color.a * opacity),
        R: channel(color.r),
        G: channel(color.g),
        B: channel(color.b),
    }
}

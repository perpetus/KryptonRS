//! Thin head, radial spark and soft glow under the capsule's outer clip.

use gpui::Rgba;
use kr_ui::tokens::search::LOADING_STREAK;
use windows::{
    Foundation::Numerics::Vector2,
    UI::Composition::{
        CompositionBrush, CompositionColorGradientStop, CompositionLinearGradientBrush,
        CompositionMappingMode, Compositor, ContainerVisual, SpriteVisual,
    },
    core::{Interface as _, Result, h},
};

use super::{
    Binder,
    brushes::{native_color, stop},
};

const FRONT: &str =
    "(host.Size.X * Clamp(m.Progress, 0, 1) + m.Exit * (m.Head + m.Outset) * m.Density)";
const HEAD_OPACITY: &str = "m.HeadMin + (m.HeadMax - m.HeadMin) * m.Pulse";
const GLOW_OPACITY: &str = "m.GlowMin + (m.GlowMax - m.GlowMin) * m.Pulse";
const BLACK: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

pub(super) struct Comet {
    root: ContainerVisual,
    head: Vec<CompositionColorGradientStop>,
    glow: Vec<CompositionColorGradientStop>,
    spark: Vec<CompositionColorGradientStop>,
}

impl Comet {
    pub(super) fn new(binder: &Binder, parent: &ContainerVisual) -> Result<Self> {
        let compositor = &binder.compositor;
        let t = LOADING_STREAK;
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        root.SetIsHitTestVisible(false)?;
        let head_width = f32::from(t.head_width);
        let glow_width = f32::from(t.head_width + t.glow_overshoot);
        let spark_radius = f32::from(t.spark_radius + t.spark_spread);
        for (key, value) in [
            (h!("Head"), head_width),
            (h!("GlowWidth"), glow_width),
            (h!("Outset"), f32::from(t.exit_outset)),
            (h!("StreakBar"), f32::from(t.bar_height)),
            (h!("ShineHeight"), f32::from(t.shine_height)),
            (h!("GlowExtent"), f32::from(t.glow_extent)),
            (h!("GlowPeak"), t.glow_peak),
            (h!("Spark"), spark_radius),
            (h!("HeadMin"), t.head_min_opacity),
            (h!("HeadMax"), t.head_max_opacity),
            (h!("GlowMin"), t.glow_min_opacity),
            (h!("GlowMax"), t.glow_max_opacity),
        ] {
            binder.metrics.InsertScalar(key, value)?;
        }

        let head_brush = horizontal(compositor)?;
        let mut head = Vec::with_capacity(t.gradient_positions.len());
        let glow_brush = horizontal(compositor)?;
        let mut glow = Vec::with_capacity(t.gradient_positions.len());
        for at in t.gradient_positions {
            let color = stop(compositor, at, BLACK, 0.0)?;
            head_brush.ColorStops()?.Append(&color)?;
            head.push(color);
            let color = stop(compositor, at * head_width / glow_width, BLACK, 0.0)?;
            glow_brush.ColorStops()?.Append(&color)?;
            glow.push(color);
        }
        glow_brush
            .ColorStops()?
            .Append(&stop(compositor, 1.0, BLACK, 0.0)?)?;
        let vertical = compositor.CreateLinearGradientBrush()?;
        vertical.SetMappingMode(CompositionMappingMode::Relative)?;
        vertical.SetStartPoint(Vector2::new(0.5, 1.0))?;
        vertical.SetEndPoint(Vector2::new(0.5, 0.0))?;
        for (at, opacity) in t.glow_mask_positions.into_iter().zip(t.glow_mask_opacity) {
            vertical
                .ColorStops()?
                .Append(&stop(compositor, at, BLACK, opacity)?)?;
        }
        let masked_glow = compositor.CreateMaskBrush()?;
        masked_glow.SetSource(&glow_brush)?;
        masked_glow.SetMask(&vertical)?;
        let glow_visual = sprite(compositor, &root, &masked_glow.cast()?)?;
        binder.bind(
            &glow_visual,
            h!("Size"),
            "Vector2(m.GlowWidth * m.Density, m.GlowExtent * m.Density)",
        )?;
        binder.bind(
            &glow_visual,
            h!("Offset"),
            &format!(
                "Vector3({FRONT} - m.Head * m.Density, host.Size.Y - m.GlowExtent * m.Density, 0)"
            ),
        )?;
        binder.bind(
            &glow_visual,
            h!("Opacity"),
            &format!("({GLOW_OPACITY}) * m.GlowPeak"),
        )?;

        let spark_brush = compositor.CreateRadialGradientBrush()?;
        spark_brush.SetMappingMode(CompositionMappingMode::Relative)?;
        spark_brush.SetEllipseCenter(Vector2::new(0.5, 0.5))?;
        spark_brush.SetEllipseRadius(Vector2::new(0.5, 0.5))?;
        let mut spark = Vec::with_capacity(t.spark_positions.len());
        for at in t.spark_positions {
            let color = stop(compositor, at, BLACK, 0.0)?;
            spark_brush.ColorStops()?.Append(&color)?;
            spark.push(color);
        }
        let spark_visual = sprite(compositor, &root, &spark_brush.cast()?)?;
        binder.bind(
            &spark_visual,
            h!("Size"),
            "Vector2(2 * m.Spark * m.Density, 2 * m.Spark * m.Density)",
        )?;
        binder.bind(&spark_visual, h!("Offset"),
            &format!("Vector3({FRONT} - m.Spark * m.Density, host.Size.Y - (m.StreakBar / 2 + m.Spark) * m.Density, 0)"))?;
        binder.bind(&spark_visual, h!("Opacity"), GLOW_OPACITY)?;

        for height in ["StreakBar", "ShineHeight"] {
            let line = sprite(compositor, &root, &head_brush.cast()?)?;
            binder.bind(
                &line,
                h!("Size"),
                &format!("Vector2(m.Head * m.Density, m.{height} * m.Density)"),
            )?;
            binder.bind(&line, h!("Offset"),
                &format!("Vector3({FRONT} - m.Head * m.Density, host.Size.Y - m.StreakBar * m.Density, 0)"))?;
            binder.bind(&line, h!("Opacity"), HEAD_OPACITY)?;
        }
        parent.Children()?.InsertAtTop(&root)?;
        Ok(Self {
            root,
            head,
            glow,
            spark,
        })
    }

    pub(super) fn visible(&self, visible: bool) -> Result<()> {
        self.root.SetIsVisible(visible && LOADING_STREAK.enabled)
    }

    pub(super) fn palette(&self, primary: Rgba) -> Result<()> {
        let t = LOADING_STREAK;
        let bright = |channel: f32| channel + (1.0 - channel) * t.shine_white_mix;
        let shine = Rgba {
            r: bright(primary.r),
            g: bright(primary.g),
            b: bright(primary.b),
            a: 1.0,
        };
        for (stops, opacities) in [(&self.head, t.head_opacity), (&self.glow, t.glow_opacity)] {
            for ((index, stop), opacity) in stops.iter().enumerate().zip(opacities) {
                let color = if index + 1 == stops.len() {
                    shine
                } else {
                    primary
                };
                stop.SetColor(native_color(color, opacity))?;
            }
        }
        for (stop, opacity) in self.spark.iter().zip(t.spark_opacity) {
            stop.SetColor(native_color(shine, opacity))?;
        }
        Ok(())
    }
}

fn horizontal(compositor: &Compositor) -> Result<CompositionLinearGradientBrush> {
    let gradient = compositor.CreateLinearGradientBrush()?;
    gradient.SetMappingMode(CompositionMappingMode::Relative)?;
    gradient.SetStartPoint(Vector2::new(0.0, 0.5))?;
    gradient.SetEndPoint(Vector2::new(1.0, 0.5))?;
    Ok(gradient)
}

fn sprite(
    compositor: &Compositor,
    root: &ContainerVisual,
    brush: &CompositionBrush,
) -> Result<SpriteVisual> {
    let sprite = compositor.CreateSpriteVisual()?;
    sprite.SetBrush(brush)?;
    sprite.SetIsHitTestVisible(false)?;
    root.Children()?.InsertAtTop(&sprite)?;
    Ok(sprite)
}

//! CPU fallback for the six bounded radial lights in the command-bar sweep.
use gpui::{
    Bounds, CompositorEdgeLight, CompositorEdgeShimmer, DevicePixels, DynamicTexture, Pixels, Rgba,
    Size, Window, point, size,
};
use kr_ui::{compositor_edge_shimmer::command_bar_edge_shimmer_style, tokens::motion::CubicBezier};

#[derive(Default)]
pub(super) struct EdgeRaster {
    texture: Option<(Size<DevicePixels>, DynamicTexture)>,
    bytes: Vec<u8>,
}

impl Drop for EdgeRaster {
    fn drop(&mut self) {
        if let Some((_, texture)) = self.texture.take() {
            texture.remove();
        }
    }
}

impl EdgeRaster {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "device bounds round to pixel edges"
    )]
    pub(super) fn draw(
        &mut self,
        bounds: Bounds<Pixels>,
        radius: Pixels,
        t: f32,
        window: &mut Window,
    ) -> Result<DynamicTexture, String> {
        let scale = window.scale_factor();
        let width = ((f32::from(bounds.origin.x + bounds.size.width) * scale).round()
            - (f32::from(bounds.origin.x) * scale).round()) as i32;
        let height = ((f32::from(bounds.origin.y + bounds.size.height) * scale).round()
            - (f32::from(bounds.origin.y) * scale).round()) as i32;
        let stride = u32::try_from(width)
            .ok()
            .filter(|&width| width > 0)
            .and_then(|width| width.checked_mul(4))
            .ok_or("invalid edge shimmer width")?;
        let rows = usize::try_from(height)
            .ok()
            .filter(|&height| height > 0)
            .ok_or("invalid edge shimmer height")?;
        let row_bytes = stride as usize;
        let len = row_bytes
            .checked_mul(rows)
            .ok_or("edge shimmer raster is too large")?;
        self.bytes.resize(len, 0);
        self.bytes.fill(0);

        let style = command_bar_edge_shimmer_style();
        let (progress, opacity) = sample(style, t);
        let card = Card {
            width: f32::from(bounds.size.width) * scale,
            height: f32::from(bounds.size.height) * scale,
            radius: f32::from(radius) * scale,
            stroke: f32::from(style.line_width) * scale,
        };
        for (is_line, light) in [(false, style.glow), (true, style.line)] {
            for (index, color) in style.colors.into_iter().enumerate().rev() {
                let wave = wave_geometry(style, light, card, index, progress, scale);
                raster_wave(
                    &mut self.bytes,
                    row_bytes,
                    card,
                    wave,
                    opacity_stops(style, color, light),
                    color,
                    is_line,
                );
            }
        }
        // Dynamic textures are straight BGRA. Rasterization accumulates
        // premultiplied channels so overlapping waves blend in their draw order.
        for [b, g, r, a] in self.bytes.as_chunks_mut::<4>().0 {
            let alpha = f32::from(*a);
            if alpha > 0.0 {
                for channel in [b, g, r] {
                    *channel = to_byte(f32::from(*channel) / alpha);
                }
                *a = to_byte(alpha / 255.0 * opacity);
            }
        }

        let size = size(DevicePixels(width), DevicePixels(height));
        if let Some((previous_size, texture)) = self.texture.take() {
            if size == previous_size {
                let result = window.update_dynamic_texture(
                    texture,
                    Bounds {
                        origin: point(DevicePixels(0), DevicePixels(0)),
                        size,
                    },
                    &self.bytes,
                    stride,
                );
                self.texture = Some((size, texture));
                result.map_err(|error| error.to_string())?;
                return Ok(texture);
            }
            texture.remove();
        }
        let texture = window
            .create_dynamic_texture(size, &self.bytes, stride)
            .map_err(|error| error.to_string())?;
        self.texture = Some((size, texture));
        Ok(texture)
    }
}

fn sample(style: CompositorEdgeShimmer, t: f32) -> (f32, f32) {
    let [x1, y1, x2, y2] = style.ease_in;
    let ease_in = CubicBezier::new(x1, y1, x2, y2);
    let [x1, y1, x2, y2] = style.ease_out;
    let ease_out = CubicBezier::new(x1, y1, x2, y2);
    let progress = if t < style.midpoint {
        0.5 * ease_in.evaluate(t / style.midpoint)
    } else {
        0.5 + 0.5 * ease_out.evaluate((t - style.midpoint) / (style.sweep_end - style.midpoint))
    };
    let opacity = if t < style.fade_in {
        ease_out.evaluate(t / style.fade_in)
    } else {
        1.0 - ease_in.evaluate((t - style.fade_out_start) / (1.0 - style.fade_out_start))
    };
    (progress * style.turn, opacity)
}

#[derive(Clone, Copy)]
struct Card {
    width: f32,
    height: f32,
    radius: f32,
    stroke: f32,
}

#[derive(Clone, Copy)]
struct Wave {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the index is one of three edge lights"
)]
fn wave_geometry(
    style: CompositorEdgeShimmer,
    light: CompositorEdgeLight,
    card: Card,
    index: usize,
    progress: f32,
    scale: f32,
) -> Wave {
    let Card { width, height, .. } = card;
    let lap = 2.0 * (width + height);
    let distance = width
        + height * 0.5
        + (style.start_offset - style.wave_gap * index as f32 + progress) * lap;
    let mut x = 0.0;
    let mut y = 0.0;
    let mut vertical = 0.0;
    let blend = 2.0 * f32::from(style.corner_blend) * scale;
    for d in [distance, distance - lap] {
        x += d.clamp(0.0, width) - (d - (width + height)).clamp(0.0, width);
        y += (d - width).clamp(0.0, height) - (d - (2.0 * width + height)).clamp(0.0, height);
        let ramp = |at: f32| ((d - at) / blend + 0.5).clamp(0.0, 1.0);
        vertical += ramp(width) - ramp(width + height) + ramp(2.0 * width + height) - ramp(lap);
    }
    let along = (width * style.share).min(f32::from(light.along) * scale);
    let across = f32::from(light.across) * scale;
    Wave {
        x,
        y,
        rx: along * (1.0 - vertical) + across * vertical,
        ry: along * vertical + across * (1.0 - vertical),
    }
}

fn opacity_stops(
    style: CompositorEdgeShimmer,
    color: Rgba,
    light: CompositorEdgeLight,
) -> [(f32, f32); 6] {
    style.falloff.map(|(position, alpha)| {
        (
            position,
            f32::from(to_byte(color.a * light.opacity * alpha)) / 255.0,
        )
    })
}

fn gradient(stops: &[(f32, f32)], radius: f32) -> f32 {
    for pair in stops.windows(2) {
        if let [(start, before), (end, after)] = pair
            && radius <= *end
        {
            let t = ((radius - start) / (end - start)).clamp(0.0, 1.0);
            return before * (1.0 - t) + after * t;
        }
    }
    stops.last().map_or(0.0, |(_, alpha)| *alpha)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "bounded finite texture coordinates convert to pixel ranges for rasterization"
)]
fn raster_wave(
    bytes: &mut [u8],
    stride: usize,
    card: Card,
    wave: Wave,
    stops: [(f32, f32); 6],
    color: Rgba,
    line: bool,
) {
    let first_row = (wave.y - wave.ry).floor().max(0.0) as usize;
    let last_row = (wave.y + wave.ry).ceil().max(0.0) as usize;
    let first_column = (wave.x - wave.rx).floor().max(0.0) as usize;
    let last_column = ((wave.x + wave.rx).ceil().max(0.0) as usize).min(stride / 4);
    if first_column >= last_column {
        return;
    }

    let half_stroke = card.stroke * 0.5;
    let radius = card.radius.min(card.width.min(card.height) * 0.5);
    let color = [color.b, color.g, color.r];
    for (y, row) in bytes
        .chunks_exact_mut(stride)
        .enumerate()
        .take(last_row)
        .skip(first_row)
    {
        let y = y as f32 + 0.5;
        let dy = ((y - wave.y) / wave.ry).powi(2);
        let Some(segment) = row.get_mut(first_column * 4..last_column * 4) else {
            continue;
        };
        for (x, [b, g, r, a]) in segment.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (first_column + x) as f32 + 0.5;
            let dx = (x - wave.x) / wave.rx;
            let radial = dx * dx + dy;
            if radial >= 1.0 {
                continue;
            }
            let qx = (x - card.width * 0.5).abs() - card.width * 0.5 + radius;
            let qy = (y - card.height * 0.5).abs() - card.height * 0.5 + radius;
            let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let edge = if line {
                (half_stroke + 0.5 - (distance + half_stroke).abs()).clamp(0.0, 1.0)
            } else {
                (0.5 - distance).clamp(0.0, 1.0)
            };
            let alpha = gradient(&stops, radial.sqrt()) * edge;
            if alpha > 0.0 {
                for (channel, source) in [b, g, r].into_iter().zip(color) {
                    *channel =
                        to_byte(source * alpha + f32::from(*channel) / 255.0 * (1.0 - alpha));
                }
                *a = to_byte(alpha + f32::from(*a) / 255.0 * (1.0 - alpha));
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded unit color in the BGRA byte range"
)]
fn to_byte(channel: f32) -> u8 {
    (255.0 * channel.clamp(0.0, 1.0)).round() as u8
}

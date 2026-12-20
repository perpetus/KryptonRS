//! Samples the native tilted gradient through a cached address glyph mask.
use gpui::{
    Bounds, CompositorTextShine, CompositorTextShineStop, DevicePixels, DynamicTexture, Pixels,
    Size, Window, point,
};
use kr_ui::FadeText;

#[derive(Default)]
pub(super) struct ShineRaster {
    mask: Vec<u8>,
    bitmap: Vec<u8>,
    cache: Option<MaskKey>,
    texture: Option<(Size<DevicePixels>, DynamicTexture)>,
}

struct MaskKey {
    text: FadeText,
    bounds: Bounds<Pixels>,
    device: Bounds<DevicePixels>,
    scale: f32,
}

impl Drop for ShineRaster {
    fn drop(&mut self) {
        if let Some((_, texture)) = self.texture.take() {
            texture.remove();
        }
    }
}

impl ShineRaster {
    #[expect(
        clippy::cast_precision_loss,
        reason = "bounds and samples are bounded device coordinates"
    )]
    pub(super) fn draw(
        &mut self,
        text: &FadeText,
        style: CompositorTextShine,
        phase: f32,
        window: &mut Window,
    ) -> Result<DynamicTexture, String> {
        let scale = window.scale_factor();
        let bounds = style.text_bounds;
        let key = self.cache.get_or_insert_with(|| MaskKey {
            text: text.clone(),
            bounds,
            device: text.rasterize_mask(bounds, &mut self.mask, window),
            scale,
        });
        if bounds != key.bounds
            || scale.to_bits() != key.scale.to_bits()
            || !text.same_mask_as(&key.text)
        {
            *key = MaskKey {
                text: text.clone(),
                bounds,
                device: text.rasterize_mask(bounds, &mut self.mask, window),
                scale,
            };
        }
        let device = key.device;
        let width = usize::try_from(device.size.width.0).map_err(|_| "invalid glyph mask width")?;
        if width == 0 || device.size.height.0 <= 0 {
            return Err("empty glyph mask".into());
        }
        let stride = u32::try_from(width.checked_mul(4).ok_or("glyph mask too large")?)
            .map_err(|_| "glyph mask stride exceeds device limits")?;
        self.bitmap.resize(self.mask.len() * 4, 0);
        let width_field = f32::from(style.field_bounds.size.width) * scale;
        let start = width_field * (style.wave_start + (style.wave_end - style.wave_start) * phase);
        let dir = if style.rtl { -1.0 } else { 1.0 };
        let x0 = if style.rtl {
            style.field_bounds.right()
        } else {
            style.field_bounds.left()
        };
        let x0 = f32::from(x0) * scale + dir * start;
        let y0 = f32::from(bounds.top() + bounds.size.height / 2.0) * scale;
        let angle = style.angle_degrees.to_radians();
        let dx = angle.sin().max(0.2);
        let dy = -angle.cos();
        let band_width = width_field * style.wave_width;
        let vx = dir * band_width * dx * dx;
        let vy = band_width * dx * dy;
        let denominator = vx * vx + vy * vy;
        if denominator <= 0.0 {
            return Err("invalid glyph band width".into());
        }
        let step_x = vx / denominator;
        let step_y = vy / denominator;
        let row_start = (device.origin.x.0 as f32 + 0.5 - x0) * step_x
            + (device.origin.y.0 as f32 + 0.5 - y0) * step_y;
        let b = byte(style.foreground.b);
        let g = byte(style.foreground.g);
        let r = byte(style.foreground.r);
        let rows = self
            .mask
            .chunks_exact(width)
            .zip(self.bitmap.chunks_exact_mut(stride as usize));
        for (y, (source, dest)) in rows.enumerate() {
            let row = row_start + y as f32 * step_y;
            for (x, (&mask, pixel)) in source.iter().zip(dest.as_chunks_mut::<4>().0).enumerate() {
                let phase = row + x as f32 * step_x;
                let alpha = if mask == 0 {
                    0
                } else {
                    byte(f32::from(mask) / 255.0 * ramp(style.stops, phase, style.band_opacity))
                };
                *pixel = [b, g, r, alpha];
            }
        }
        if let Some((previous, texture)) = self.texture.take() {
            if previous == device.size {
                let area = Bounds::new(point(DevicePixels(0), DevicePixels(0)), device.size);
                let update = window.update_dynamic_texture(texture, area, &self.bitmap, stride);
                self.texture = Some((device.size, texture));
                update.map_err(|error| error.to_string())?;
                return Ok(texture);
            }
            texture.remove();
        }
        let texture = window
            .create_dynamic_texture(device.size, &self.bitmap, stride)
            .map_err(|error| error.to_string())?;
        self.texture = Some((device.size, texture));
        Ok(texture)
    }
}

fn ramp(stops: &[CompositorTextShineStop], position: f32, opacity: f32) -> f32 {
    let alpha = |stop: &CompositorTextShineStop| f32::from(byte(stop.opacity * opacity)) / 255.0;
    for stops in stops.windows(2) {
        if let [a, b] = stops
            && position <= b.position
        {
            let phase = ((position - a.position) / (b.position - a.position)).clamp(0.0, 1.0);
            return alpha(a) * (1.0 - phase) + alpha(b) * phase;
        }
    }
    stops.last().map_or(0.0, alpha)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "normalized alpha is rounded to a BGRA byte"
)]
fn byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

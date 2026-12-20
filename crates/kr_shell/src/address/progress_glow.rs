//! Same-scene fallback for the two masked full-capsule light layers.
use gpui::{Bounds, DevicePixels, DynamicTexture, Pixels, Rgba, Size, Window, point, size};
use kr_ui::tokens::search::LOADING_PROGRESS as T;

use super::progress::{lerp_rgba, sample_stops};

#[derive(Clone, Copy)]
pub(super) struct GlowSample {
    pub(super) progress: f32,
    pub(super) shimmer: Option<f32>,
    pub(super) accent: Rgba,
    pub(super) leading: Rgba,
    pub(super) foreground: Rgba,
    pub(super) rtl: bool,
}

#[derive(PartialEq)]
struct RasterKey {
    size: Size<DevicePixels>,
    values: [u32; 16],
    rtl: bool,
}

#[derive(Default)]
pub(super) struct ProgressGlow {
    pixels: Vec<u8>,
    columns: Vec<GlowColumn>,
    cached: Option<RasterKey>,
    texture: Option<(Size<DevicePixels>, DynamicTexture)>,
}

struct GlowColumn {
    x: f32,
    radial_x_squared: f32,
    wave: f32,
    fill: Rgba,
}

impl Drop for ProgressGlow {
    fn drop(&mut self) {
        if let Some((_, texture)) = self.texture.take() {
            texture.remove();
        }
    }
}

impl ProgressGlow {
    pub(super) fn texture(&self) -> Option<DynamicTexture> {
        self.texture.map(|(_, texture)| texture)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "bounded physical texture dimensions derive from a small client-area field"
    )]
    pub(super) fn draw(
        &mut self,
        bounds: Bounds<Pixels>,
        radius: Pixels,
        frame: GlowSample,
        window: &mut Window,
    ) -> Option<DynamicTexture> {
        let scale = window.scale_factor();
        let w = f32::from(bounds.size.width) * scale;
        let h = f32::from(bounds.size.height) * scale;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let extent = size(DevicePixels(w.ceil() as i32), DevicePixels(h.ceil() as i32));
        let radius = (f32::from(radius) * scale).clamp(0.0, w.min(h) * 0.5);
        let key = RasterKey {
            size: extent,
            values: [
                w,
                h,
                radius,
                scale,
                frame.progress,
                frame.shimmer.unwrap_or(-1.0),
                frame.accent.r,
                frame.accent.g,
                frame.accent.b,
                frame.leading.r,
                frame.leading.g,
                frame.leading.b,
                frame.foreground.r,
                frame.foreground.g,
                frame.foreground.b,
                frame.foreground.a,
            ]
            .map(f32::to_bits),
            rtl: frame.rtl,
        };
        if self.cached.as_ref() == Some(&key)
            && let Some((_, texture)) = self.texture
        {
            return Some(texture);
        }
        let columns = u32::try_from(extent.width.0).ok()?;
        let rows = usize::try_from(extent.height.0).ok()?;
        let stride = columns.checked_mul(4)?;
        let bytes = (stride as usize).checked_mul(rows)?;
        self.pixels.resize(bytes, 0);
        let bar = f32::from(T.bar_height) * scale;
        let front = w * frame.progress;
        let rx = (front * T.highlight_radius_x).max(h * T.highlight_radius_y);
        let ry = bar.max(h);
        let ramp = frame
            .shimmer
            .map(|phase| w * (T.wave_start + (T.wave_end - T.wave_start) * phase));
        // The source and the mask each map across the full capsule.
        // The progress-width clip belongs to the two bottom-edge copies only.
        let x_step = w / columns as f32;
        let y_step = h / rows as f32;
        self.columns.clear();
        self.columns.extend((0..columns).map(|x| {
            let x = (x as f32 + 0.5) * x_step;
            let edge_x = if frame.rtl { w - x } else { x };
            let nx = (edge_x - front) / rx;
            GlowColumn {
                x,
                radial_x_squared: nx * nx,
                wave: ramp.map_or(0.0, |start| {
                    sample_stops(
                        &T.wave_gradient_positions,
                        &T.wave_gradient_opacity,
                        (edge_x - start) / (T.wave_width * w),
                    )
                }) * frame.foreground.a,
                fill: lerp_rgba(frame.leading, frame.accent, edge_x / bar.max(front)),
            }
        }));
        for (y, row) in self.pixels.chunks_exact_mut(stride as usize).enumerate() {
            let y = (y as f32 + 0.5) * y_step;
            let ny = (y - h) / ry;
            let radial_y_squared = ny * ny;
            for (column, pixel) in self.columns.iter().zip(row.as_chunks_mut::<4>().0) {
                let mask = sample_stops(
                    &T.mask_gradient_positions,
                    &T.mask_gradient_opacity,
                    (column.radial_x_squared + radial_y_squared).sqrt(),
                ) * T.mask_color.a;
                let wave = column.wave * mask;
                let base = mask * (1.0 - wave);
                let combined = base + wave;
                let rounded = if radius > 0.0 {
                    let dx = (column.x - w * 0.5).abs() - (w * 0.5 - radius);
                    let dy = (y - h * 0.5).abs() - (h * 0.5 - radius);
                    let distance = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                        + dx.max(dy).min(0.0)
                        - radius;
                    (0.5 - distance).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if combined > 0.0 && rounded > 0.0 {
                    let blended = lerp_rgba(column.fill, frame.foreground, wave / combined);
                    *pixel = [
                        byte(blended.b),
                        byte(blended.g),
                        byte(blended.r),
                        byte(combined * rounded),
                    ];
                } else {
                    *pixel = [0; 4];
                }
            }
        }
        let texture = if let Some((previous, texture)) = self.texture.take() {
            if previous == extent {
                let area = Bounds::new(point(DevicePixels(0), DevicePixels(0)), extent);
                let result = window.update_dynamic_texture(texture, area, &self.pixels, stride);
                self.texture = Some((extent, texture));
                result.ok()?;
                texture
            } else {
                texture.remove();
                window
                    .create_dynamic_texture(extent, &self.pixels, stride)
                    .ok()?
            }
        } else {
            window
                .create_dynamic_texture(extent, &self.pixels, stride)
                .ok()?
        };
        self.texture = Some((extent, texture));
        self.cached = Some(key);
        Some(texture)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "normalized channels are clamped to a byte"
)]
fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

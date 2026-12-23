//! Hue, saturation and value as the colour picker keeps them.

use gpui::Rgba;

/// Hue in degrees up to 359; saturation and value up to one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Hsv {
    pub(super) h: f32,
    pub(super) s: f32,
    pub(super) v: f32,
}

pub(super) const MAX_HUE: f32 = 359.0;

impl Hsv {
    pub(super) fn from_rgb([r, g, b]: [u8; 3]) -> Self {
        let [r, g, b] = [r, g, b].map(|channel| f32::from(channel) / 255.0);
        let max = r.max(g).max(b);
        let chroma = max - r.min(g).min(b);
        if chroma <= 0.0 {
            return Self {
                h: 0.0,
                s: 0.0,
                v: max,
            };
        }
        let sector = if r >= max {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if g >= max {
            2.0 + (b - r) / chroma
        } else {
            4.0 + (r - g) / chroma
        };
        Self {
            h: 60.0 * sector,
            s: chroma / max,
            v: max,
        }
    }

    pub(super) fn rgb(self) -> [u8; 3] {
        let chroma = self.v * self.s;
        let floor = self.v - chroma;
        let sector = self.h.rem_euclid(360.0) / 60.0;
        let middle = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = if sector < 1.0 {
            (chroma, middle, 0.0)
        } else if sector < 2.0 {
            (middle, chroma, 0.0)
        } else if sector < 3.0 {
            (0.0, chroma, middle)
        } else if sector < 4.0 {
            (0.0, middle, chroma)
        } else if sector < 5.0 {
            (middle, 0.0, chroma)
        } else {
            (chroma, 0.0, middle)
        };
        [r, g, b].map(|channel| byte(channel + floor))
    }

    /// The same hue and saturation at full value.
    pub(super) const fn bright(self) -> Self {
        Self { v: 1.0, ..self }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a clamped, rounded colour channel"
)]
fn byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub(super) fn opaque([r, g, b]: [u8; 3]) -> Rgba {
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
}

/// Whether a light mark stands out more than a dark one on `color`, by its
/// relative luminance.
pub(super) fn needs_light_mark(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(|channel| {
        let channel = f32::from(channel);
        if channel <= 10.0 {
            channel / 3294.0
        } else {
            (channel / 269.0 + 0.0513).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b <= 0.5
}

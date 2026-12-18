use super::color::Color;

pub(crate) fn srgb_channel_to_linear(channel: u8) -> f32 {
    let srgb = f32::from(channel) / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

#[must_use]
pub fn relative_luminance(color: Color) -> f32 {
    0.2126 * srgb_channel_to_linear(color.r())
        + 0.7152 * srgb_channel_to_linear(color.g())
        + 0.0722 * srgb_channel_to_linear(color.b())
}

#[must_use]
pub const fn contrast(first: f32, second: f32) -> f32 {
    let lighter = if first < second { second } else { first };
    let darker = if second < first { second } else { first };
    (lighter + 0.05) / (darker + 0.05)
}

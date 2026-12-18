/// Packed 0xAARRGGBB with straight alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Color(pub u32);

impl Color {
    #[must_use]
    pub const fn a(self) -> u8 {
        self.0.to_be_bytes()[0]
    }

    #[must_use]
    pub const fn r(self) -> u8 {
        self.0.to_be_bytes()[1]
    }

    #[must_use]
    pub const fn g(self) -> u8 {
        self.0.to_be_bytes()[2]
    }

    #[must_use]
    pub const fn b(self) -> u8 {
        self.0.to_be_bytes()[3]
    }

    #[must_use]
    pub const fn from_argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self(u32::from_be_bytes([a, r, g, b]))
    }

    #[must_use]
    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self((self.0 & 0x00ff_ffff) | (alpha as u32) << 24)
    }
}

/// Blends from `from` at zero to `to` at one, channel by channel.
#[must_use]
pub const fn mix(from: Color, to: Color, t: f32) -> Color {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The source rounds the interpolated colour channel to a byte"
    )]
    const fn lerp(from: u8, to: u8, t: f32) -> u8 {
        (from as f32 + (to as f32 - from as f32) * t).round() as u8
    }

    let t = t.clamp(0.0, 1.0);
    Color::from_argb(
        lerp(from.a(), to.a(), t),
        lerp(from.r(), to.r(), t),
        lerp(from.g(), to.g(), t),
        lerp(from.b(), to.b(), t),
    )
}

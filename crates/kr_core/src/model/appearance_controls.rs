/// How a view resolves its themed corner radii.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum CornerStyle {
    #[default]
    Rounded,
    Square,
    Subtle,
    Round,
}

/// Preferred density of rows that support resizing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum RowHeight {
    #[default]
    Regular,
    Compact,
    Spacious,
}

/// Whether to follow the system's reduced-motion setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ReduceMotion {
    #[default]
    System,
    Always,
    Never,
}

/// Preferred duration scaling for transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum AnimationSpeed {
    #[default]
    Standard,
    Slow,
    Quick,
}

/// Customization options supplied by the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppearanceControls {
    pub corners: CornerStyle,
    pub rows: RowHeight,
    pub reduce_motion: ReduceMotion,
    pub animation_speed: AnimationSpeed,
    pub font_size: u32,
    pub opacity: u32,
    pub available: bool,
}

/// Lowest supported interface font size.
pub const MINIMUM_INTERFACE_FONT: u32 = 11;
/// Highest supported interface font size.
pub const MAXIMUM_INTERFACE_FONT: u32 = 20;
/// Lowest acrylic window opacity percentage.
pub const MINIMUM_CHROME_OPACITY: u32 = 30;
/// Highest acrylic window opacity percentage.
pub const MAXIMUM_CHROME_OPACITY: u32 = 100;

/// Zero selects the system default. Explicit values are clamped to the supported range.
#[must_use]
pub const fn clamp_appearance_value(value: u32, minimum: u32, maximum: u32) -> u32 {
    if value == 0 {
        0
    } else if value < minimum {
        minimum
    } else if value > maximum {
        maximum
    } else {
        value
    }
}

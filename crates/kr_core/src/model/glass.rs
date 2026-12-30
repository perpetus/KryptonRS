/// Rendering mode for the glass effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum GlassMode {
    #[default]
    Off,
    Performance,
    Quality,
}

/// Surface that requests a glass treatment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum GlassRole {
    Address,
    ActiveTab,
    Essential,
    Panel,
    Menu,
    Search,
    /// The tab switcher over the page.
    Switcher,
}

/// Platform capabilities and accessibility settings that constrain glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassAvailability {
    pub hardware: bool,
    pub transparency: bool,
    pub high_contrast: bool,
    pub energy_saver: bool,
}

impl Default for GlassAvailability {
    fn default() -> Self {
        Self {
            hardware: true,
            transparency: true,
            high_contrast: false,
            energy_saver: false,
        }
    }
}

/// Performance is a static tint and rim. Quality allows live refraction.
#[must_use]
pub const fn resolve_glass_mode(requested: GlassMode, available: GlassAvailability) -> GlassMode {
    if matches!(requested, GlassMode::Off)
        || !available.hardware
        || !available.transparency
        || available.high_contrast
    {
        GlassMode::Off
    } else if matches!(requested, GlassMode::Quality) && !available.energy_saver {
        GlassMode::Quality
    } else {
        GlassMode::Performance
    }
}

/// Performance leaves the panel surface untreated.
#[must_use]
pub const fn glass_eligible(mode: GlassMode, role: GlassRole) -> bool {
    match mode {
        GlassMode::Off => false,
        GlassMode::Performance => !matches!(role, GlassRole::Panel),
        GlassMode::Quality => true,
    }
}

/// Panels, menus, search and the tab switcher use the same glass profile.
#[must_use]
pub const fn glass_uses_panel_profile(role: GlassRole) -> bool {
    matches!(
        role,
        GlassRole::Panel | GlassRole::Menu | GlassRole::Search | GlassRole::Switcher
    )
}

/// Only Quality surfaces floating over a page can refract a live page copy.
#[must_use]
pub const fn glass_uses_live_backdrop(mode: GlassMode, role: GlassRole) -> bool {
    matches!(mode, GlassMode::Quality) && glass_uses_panel_profile(role)
}

/// Whether this system's interface can draw glass at all.
pub const GLASS_SUPPORTED: bool = cfg!(target_os = "windows");

/// Whether popups were asked to show the page through glass.
#[must_use]
pub const fn wants_live_glass(mode: GlassMode) -> bool {
    GLASS_SUPPORTED && matches!(mode, GlassMode::Quality)
}

/// Fixed resolution of a precomputed refraction profile.
pub const GLASS_CURVE_SAMPLES: usize = 256;

/// Refraction offsets in DIPs.
pub type GlassCurve = [f32; GLASS_CURVE_SAMPLES];

/// Bezel profile used to precompute the refraction curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassSurfaceProfile {
    #[default]
    ConvexCircle,
    ConvexSquircle,
}

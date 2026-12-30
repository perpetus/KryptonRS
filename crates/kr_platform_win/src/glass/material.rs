//! What each kind of glass looks like, and the constants its shader reads.
//!
//! The optical values are the presets of WinUI.Composition.Hlsl
//! (`LiquidGlassPresets.cpp`; MIT, Copyright (c) 2026 hoshiizumiya). See
//! `THIRD_PARTY_NOTICES.md`. The search box and the panel blur more than their
//! presets' 1 DIP, which leaves the page's text as sharp as the text on them.

/// The surface a piece of glass covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassPreset {
    /// Menus, dropdowns, prompts and small panels.
    FloatingPanel,
    /// The search bar and its results.
    SearchBox,
    /// The tab switcher.
    TabBar,
    /// The sidebar and toolbar that slide out over the page.
    Panel,
}

/// Optical values in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GlassMaterial {
    pub(super) blur_radius: f32,
    refraction: f32,
    dispersion: f32,
    bezel: f32,
    thickness: f32,
    refractive_index: f32,
    highlight: f32,
    highlight_sharpness: f32,
    specular_saturation: f32,
    tint_opacity: f32,
    inner_shadow: f32,
}

/// Light from the upper right and the lower left, in radians.
const LIGHT_ANGLE: f32 = -0.95;
/// The outline's corners are arcs, like those of the cards that glass covers.
const SHAPE_ROUNDNESS: f32 = 2.0;
const BORDER_THICKNESS: f32 = 1.5;
const SPECULAR_WIDTH: f32 = 1.0;
/// Room for the colour fringes and the rim's sampling footprint.
const LENS_MARGIN: f32 = 16.0;

/// What the brightest page is dimmed to under light text, and the darkest page
/// is lifted to under dark text, both in sRGB.
const DARK_THEME_CEILING: f32 = 0.36;
const LIGHT_THEME_FLOOR: f32 = 0.68;
/// The glass's own colour under each theme.
const DARK_TINT: [f32; 3] = [0.11, 0.11, 0.12];
const LIGHT_TINT: [f32; 3] = [1.0, 1.0, 1.0];

impl GlassPreset {
    pub(super) const fn material(self) -> GlassMaterial {
        match self {
            Self::FloatingPanel => GlassMaterial {
                blur_radius: 8.0,
                refraction: 18.0,
                dispersion: 0.35,
                bezel: 24.0,
                thickness: 80.0,
                refractive_index: 1.38,
                highlight: 0.32,
                highlight_sharpness: 1.8,
                specular_saturation: 5.0,
                tint_opacity: 0.14,
                inner_shadow: 0.05,
            },
            Self::SearchBox => GlassMaterial {
                blur_radius: 7.0,
                refraction: 16.8,
                dispersion: 0.35,
                bezel: 27.0,
                thickness: 70.0,
                refractive_index: 1.5,
                highlight: 0.2,
                highlight_sharpness: 1.7,
                specular_saturation: 4.0,
                tint_opacity: 0.05,
                inner_shadow: 0.04,
            },
            Self::TabBar => GlassMaterial {
                blur_radius: 3.0,
                refraction: 20.0,
                dispersion: 0.45,
                bezel: 26.0,
                thickness: 82.0,
                refractive_index: 1.42,
                highlight: 0.38,
                highlight_sharpness: 1.7,
                specular_saturation: 6.0,
                tint_opacity: 0.12,
                inner_shadow: 0.05,
            },
            Self::Panel => GlassMaterial {
                blur_radius: 10.0,
                refraction: 24.0,
                dispersion: 0.45,
                bezel: 29.0,
                thickness: 90.0,
                refractive_index: 1.3,
                highlight: 0.4,
                highlight_sharpness: 1.6,
                specular_saturation: 6.0,
                tint_opacity: 0.12,
                inner_shadow: 0.05,
            },
        }
    }

    /// How far around itself the glass reads the page, in DIPs.
    pub(super) const fn sampling_margin(self) -> f32 {
        self.material().blur_radius + LENS_MARGIN
    }
}

/// One piece of glass over a browser window, in physical pixels of its client
/// area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GlassGeometry {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) corner_radius: f32,
    pub(super) scale: f32,
}

/// Everything the renderer needs to know about one surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlassLook {
    pub(crate) preset: GlassPreset,
    pub(crate) dark: bool,
}

/// The blur pass's constant buffer.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct BlurConstants {
    pub(super) source_origin: [f32; 2],
    pub(super) source_size: [f32; 2],
    pub(super) kernel_step: [f32; 2],
    pub(super) center_weight: f32,
    pub(super) unused: f32,
    pub(super) source_minimum: [f32; 2],
    pub(super) source_maximum: [f32; 2],
    pub(super) pairs: [[f32; 4]; 5],
}

/// The glass pass's constant buffer.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct GlassConstants {
    surface_size: [f32; 2],
    scale: f32,
    corner_radius: f32,
    surface_origin: [f32; 2],
    texel: [f32; 2],
    refraction_strength: f32,
    refraction_normalization: f32,
    bezel_width: f32,
    glass_thickness: f32,
    refractive_index: f32,
    dispersion_strength: f32,
    dispersion_range: f32,
    shape_roundness: f32,
    highlight_strength: f32,
    highlight_sharpness: f32,
    specular_width: f32,
    specular_saturation: f32,
    light_angle: f32,
    border_thickness: f32,
    inner_shadow_strength: f32,
    saturation: f32,
    tint: [f32; 4],
    legibility: f32,
    keeps_dark: f32,
    pointer_strength: f32,
    pointer_reach: f32,
    pointer: [f32; 2],
    unused: [f32; 2],
    page_minimum: [f32; 2],
    page_maximum: [f32; 2],
}

/// Where a surface's page lies in the blurred texture.
#[derive(Clone, Copy)]
pub(super) struct PagePlacement {
    /// The surface's top left corner, in the texture's coordinates.
    pub(super) origin: [f32; 2],
    /// One pixel, in the texture's coordinates.
    pub(super) texel: [f32; 2],
    /// The used part of the texture, half a pixel inside its edges.
    pub(super) minimum: [f32; 2],
    pub(super) maximum: [f32; 2],
}

impl GlassConstants {
    pub(super) fn new(look: GlassLook, geometry: &GlassGeometry, page: PagePlacement) -> Self {
        let material = look.preset.material();
        let scale = geometry.scale;
        let size = [geometry.width as f32, geometry.height as f32];
        let [red, green, blue] = if look.dark { DARK_TINT } else { LIGHT_TINT };
        Self {
            surface_size: size,
            scale,
            corner_radius: geometry.corner_radius,
            surface_origin: page.origin,
            texel: page.texel,
            refraction_strength: material.refraction,
            refraction_normalization: refraction_normalization(&material),
            bezel_width: material.bezel * scale,
            glass_thickness: material.thickness * scale,
            refractive_index: material.refractive_index,
            dispersion_strength: material.dispersion,
            dispersion_range: 1.0,
            shape_roundness: SHAPE_ROUNDNESS,
            highlight_strength: material.highlight,
            highlight_sharpness: material.highlight_sharpness,
            specular_width: SPECULAR_WIDTH,
            specular_saturation: material.specular_saturation,
            light_angle: LIGHT_ANGLE,
            border_thickness: BORDER_THICKNESS * scale,
            inner_shadow_strength: material.inner_shadow,
            saturation: 1.0,
            tint: [red, green, blue, material.tint_opacity],
            legibility: legibility(look.dark, material.tint_opacity),
            keeps_dark: if look.dark { 1.0 } else { 0.0 },
            pointer_strength: 0.0,
            pointer_reach: 0.0,
            pointer: [0.0, 0.0],
            unused: [0.0, 0.0],
            page_minimum: page.minimum,
            page_maximum: page.maximum,
        }
    }
}

/// How strongly the page's range is compressed so that, with the tint on top,
/// its extreme lands on the theme's limit.
fn legibility(dark: bool, tint_opacity: f32) -> f32 {
    // Distances from the end of the range that the theme's text doesn't use.
    let (limit, tint) = if dark {
        (DARK_THEME_CEILING, DARK_TINT[2])
    } else {
        (1.0 - LIGHT_THEME_FLOOR, 1.0 - LIGHT_TINT[2])
    };
    let page = (limit - tint * tint_opacity) / (1.0 - tint_opacity);
    page.clamp(0.05, 1.0).recip() - 1.0
}

fn surface_height(t: f32) -> f32 {
    let side = 1.0 - t.clamp(0.0, 2.0);
    (1.0 - side.powi(4)).clamp(0.0, 1.0).sqrt().sqrt()
}

/// How far the lens moves the page at `t` along the bezel, in DIPs.
fn refraction_distance(t: f32, material: &GlassMaterial) -> f32 {
    const DELTA: f32 = 0.0001;
    let height = surface_height(t);
    let slope = (surface_height(t + DELTA) - height) / DELTA;
    let length = slope.hypot(1.0);
    let (normal_x, normal_y) = (-slope / length, -length.recip());
    let eta = material.refractive_index.recip();
    let passes = 1.0 - eta * eta * (1.0 - normal_y * normal_y);
    if passes < 0.0 {
        return 0.0;
    }
    let pull = eta * normal_y + passes.sqrt();
    let vertical = eta - pull * normal_y;
    if vertical.abs() <= 1e-6 {
        return 0.0;
    }
    -pull * normal_x * ((height * material.bezel + material.thickness) / vertical)
}

/// The reference encodes displacements relative to the material's largest one,
/// in 127 of 255 steps, and scales them back by a hundredth of it.
fn refraction_normalization(material: &GlassMaterial) -> f32 {
    let largest = (0_u16..128)
        .map(|index| refraction_distance(f32::from(index) / 128.0, material).abs())
        .fold(0.0, f32::max);
    largest * (127.0 / 255.0) / 100.0
}

/// The blur's kernel, as the weight of its middle and the offsets and weights
/// of ten bilinear pairs.
pub(super) fn blur_kernel() -> (f32, [[f32; 4]; 5]) {
    const RADIUS: u16 = 20;
    let sigma = f32::from(RADIUS) / 3.0;
    let weight = |tap: u16| (-0.5 * (f32::from(tap) / sigma).powi(2)).exp();
    let total = (1..=RADIUS)
        .map(weight)
        .sum::<f32>()
        .mul_add(2.0, weight(0));
    let pair = |first: u16| {
        let (near, far) = (weight(first), weight(first + 1));
        let sum = near + far;
        (f32::from(first) + far / sum, sum / total)
    };
    let mut first = 1;
    let pairs = std::array::from_fn(|_| {
        let (near_offset, near_weight) = pair(first);
        let (far_offset, far_weight) = pair(first + 2);
        first += 4;
        [near_offset, near_weight, far_offset, far_weight]
    });
    (weight(0) / total, pairs)
}

/// The blur's radius as a distance between its kernel's steps, in pixels.
pub(super) fn blur_spacing(look: GlassLook, scale: f32) -> f32 {
    look.preset.material().blur_radius * scale / 20.0
}

//! Editor presets from the shared design tokens, in browser index order.

use crate::core::{color::Color, geometry::Point};
use crate::model::workspace_theme::{ThemeColorMode, ThemeHarmony};

/// A colour dial preset and its swatch.
#[derive(Clone, Copy, Debug)]
pub struct ThemePreset {
    pub page: usize,
    pub color: Color,
    pub point: Point,
    pub lightness: f32,
    pub points: usize,
    pub harmony: ThemeHarmony,
    pub mode: ThemeColorMode,
}

const fn preset(
    page: usize,
    color: u32,
    point: Point,
    lightness: f32,
    points: usize,
    harmony: ThemeHarmony,
    mode: ThemeColorMode,
) -> ThemePreset {
    ThemePreset {
        page,
        color: Color(color),
        point,
        lightness,
        points,
        harmony,
        mode,
    }
}

/// The source preset table, ordered by index then by page.
pub const THEME_PRESETS: [ThemePreset; 41] = [
    preset(
        0,
        0xfff4efdf,
        Point { x: 240.0, y: 240.0 },
        90.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xfff0b8cd,
        Point { x: 233.0, y: 157.0 },
        80.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xffe9c3e3,
        Point { x: 236.0, y: 111.0 },
        80.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xffda7682,
        Point { x: 234.0, y: 173.0 },
        70.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xffeb8570,
        Point { x: 220.0, y: 187.0 },
        70.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xffdcce7f,
        Point { x: 225.0, y: 237.0 },
        60.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xff5becad,
        Point { x: 147.0, y: 195.0 },
        60.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        0,
        0xff919bb5,
        Point { x: 81.0, y: 84.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xfff5edd6,
        Point { x: 240.0, y: 240.0 },
        90.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xfff3bede,
        Point { x: 233.0, y: 157.0 },
        85.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xffe5b3e4,
        Point { x: 236.0, y: 111.0 },
        80.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xffeb7a9f,
        Point { x: 234.0, y: 173.0 },
        70.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xfff2737b,
        Point { x: 220.0, y: 187.0 },
        70.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xffddcd55,
        Point { x: 225.0, y: 237.0 },
        60.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xff4be7d2,
        Point { x: 147.0, y: 195.0 },
        60.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        1,
        0xff7a849e,
        Point { x: 81.0, y: 84.0 },
        55.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff5d566a,
        Point { x: 171.0, y: 72.0 },
        10.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff997096,
        Point { x: 265.0, y: 79.0 },
        40.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff956066,
        Point { x: 301.0, y: 176.0 },
        35.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff9c6645,
        Point { x: 237.0, y: 210.0 },
        30.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff517b6c,
        Point { x: 91.0, y: 228.0 },
        30.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff576e75,
        Point { x: 67.0, y: 159.0 },
        25.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff836d5f,
        Point { x: 314.0, y: 235.0 },
        20.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        2,
        0xff447464,
        Point { x: 118.0, y: 215.0 },
        20.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff171122,
        Point { x: 171.0, y: 72.0 },
        10.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff804c7c,
        Point { x: 265.0, y: 79.0 },
        40.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff7a3840,
        Point { x: 301.0, y: 176.0 },
        35.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff834116,
        Point { x: 237.0, y: 210.0 },
        30.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff2d6c55,
        Point { x: 91.0, y: 228.0 },
        30.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff2d4a53,
        Point { x: 67.0, y: 159.0 },
        25.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff402f26,
        Point { x: 314.0, y: 235.0 },
        20.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        3,
        0xff16503d,
        Point { x: 118.0, y: 215.0 },
        20.0,
        3,
        ThemeHarmony::Analogous,
        ThemeColorMode::Lightness,
    ),
    preset(
        4,
        0xffe0e0e0,
        Point { x: 340.0, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xffe0e0e0,
        Point { x: 337.5, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xffc0c0c0,
        Point { x: 315.0, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xffa0a0a0,
        Point { x: 292.5, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xff808080,
        Point { x: 270.0, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xff606060,
        Point { x: 247.5, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xff404040,
        Point { x: 225.0, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xff202020,
        Point { x: 202.5, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
    preset(
        4,
        0xff000000,
        Point { x: 180.0, y: 180.0 },
        50.0,
        1,
        ThemeHarmony::Floating,
        ThemeColorMode::Grayscale,
    ),
];

/// Number of pages in the preset picker.
pub const THEME_PRESET_PAGE_COUNT: usize = match THEME_PRESETS.last() {
    Some(preset) => preset.page + 1,
    None => 0,
};

/// Most swatches in any preset page.
#[expect(
    clippy::indexing_slicing,
    reason = "The compile-time loop and preset page numbers are bounded by the generated table sizes"
)]
pub const MAX_THEME_PRESETS_PER_PAGE: usize = {
    let mut counts = [0; THEME_PRESET_PAGE_COUNT];
    let mut maximum = 0;
    let mut index = 0;
    while index < THEME_PRESETS.len() {
        let count = &mut counts[THEME_PRESETS[index].page];
        *count += 1;
        if *count > maximum {
            maximum = *count;
        }
        index += 1;
    }
    maximum
};

/// Borrow a preset page and its first permanent browser index.
#[must_use]
pub fn theme_preset_page(page: usize) -> (usize, &'static [ThemePreset]) {
    let first = THEME_PRESETS.partition_point(|preset| preset.page < page);
    let end = THEME_PRESETS.partition_point(|preset| preset.page <= page);
    (first, THEME_PRESETS.split_at(end).0.split_at(first).1)
}

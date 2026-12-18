use std::{f32::consts::TAU, fmt::Write as _};

use crate::core::{color::Color, ids::TabId};
use crate::metrics::boost::{
    DEFAULT_BRIGHTNESS, DEFAULT_CONTRAST, DEFAULT_SATURATION, INITIAL_HUE, INITIAL_SATURATION,
    SECONDARY_HUE_DELTA,
};
use crate::model::{
    routing::RoutingMatch,
    workspace_theme::{ThemeScheme, hsl, theme_from_accent},
};

/// A browser command for persistent user styling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum BoostEdit {
    Preview,
    Commit,
    Cancel,
    Remove,
    Zap,
    Focus,
    Share,
}

/// Text transformation in compiled styles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum BoostLetterCase {
    #[default]
    Site,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// Colour scheme requested by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum BoostAppearance {
    #[default]
    Site,
    Light,
    Dark,
}

/// Font families supported by the Boost font chooser. Index zero inherits the page font.
pub const BOOST_FONTS: [&str; 20] = [
    "",
    "Arial",
    "Verdana",
    "Tahoma",
    "Trebuchet MS",
    "Segoe UI",
    "Georgia",
    "Times New Roman",
    "Palatino Linotype",
    "Cambria",
    "Consolas",
    "Cascadia Mono",
    "Lucida Console",
    "Courier New",
    "Bahnschrift",
    "Segoe Script",
    "Ink Free",
    "Gabriola",
    "Impact",
    "Comic Sans MS",
];

/// A validated index into the font chooser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoostFont(usize);

impl BoostFont {
    /// Rejects indices unknown to this version of the chooser.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < BOOST_FONTS.len() {
            Some(Self(index))
        } else {
            None
        }
    }

    /// Returns the index published by the browser.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }

    /// Returns the explicit family, if one is selected.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "The private font index is validated by construction"
    )]
    pub const fn family(self) -> Option<&'static str> {
        if self.0 == 0 {
            None
        } else {
            Some(BOOST_FONTS[self.0])
        }
    }
}

/// The editable values of a Boost before the browser confirms an edit.
#[derive(Clone, Debug, PartialEq)]
pub struct BoostDraft {
    pub id: u64,
    pub revision: u64,
    pub serial: u32,
    pub tab: Option<TabId>,
    pub name: String,
    pub pattern: String,
    pub css: String,
    pub zapped: String,
    pub focused: String,
    pub background: Color,
    pub foreground: Color,
    pub accent: Color,
    pub font: BoostFont,
    pub size: u32,
    pub letter_case: BoostLetterCase,
    pub appearance: BoostAppearance,
    pub match_kind: RoutingMatch,
    pub enabled: bool,
    pub contrast: f32,
    pub brightness: f32,
    pub saturation: f32,
    pub palette_hue: f32,
    pub palette_distance: f32,
    pub secondary_rotation: f32,
    pub invert_colors: bool,
    pub color_enabled: bool,
    pub auto_theme: bool,
    pub palette_set: bool,
}

impl Default for BoostDraft {
    fn default() -> Self {
        Self {
            id: 0,
            revision: 0,
            serial: 0,
            tab: None,
            name: String::new(),
            pattern: String::new(),
            css: String::new(),
            zapped: String::new(),
            focused: String::new(),
            background: Color::default(),
            foreground: Color::default(),
            accent: Color::default(),
            font: BoostFont::default(),
            size: 100,
            letter_case: BoostLetterCase::Site,
            appearance: BoostAppearance::Site,
            match_kind: RoutingMatch::Domain,
            enabled: true,
            contrast: DEFAULT_CONTRAST,
            brightness: DEFAULT_BRIGHTNESS,
            saturation: DEFAULT_SATURATION,
            palette_hue: INITIAL_HUE,
            palette_distance: INITIAL_SATURATION,
            secondary_rotation: SECONDARY_HUE_DELTA,
            invert_colors: false,
            color_enabled: false,
            auto_theme: false,
            palette_set: false,
        }
    }
}

/// The current Boost draft and whether it is receiving a page selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoostEditorState {
    pub open: bool,
    pub picking: bool,
    pub draft: BoostDraft,
}

/// Checks browser limits and rejects selectors that contain declaration braces.
#[must_use]
pub fn valid_boost(value: &BoostDraft) -> bool {
    value.tab.is_some()
        && !value.name.is_empty()
        && !value.pattern.is_empty()
        && (50..=200).contains(&value.size)
        && [
            (value.name.as_str(), 256),
            (&value.pattern, 2048),
            (&value.css, 256 * 1024),
            (&value.zapped, 16384),
            (&value.focused, 4096),
        ]
        .into_iter()
        .all(|(text, limit)| text.len() <= limit && !text.contains('\0'))
        && [
            value.contrast,
            value.brightness,
            value.saturation,
            value.palette_hue,
            value.palette_distance,
            value.secondary_rotation,
        ]
        .into_iter()
        .all(|channel| (0.0..=1.0).contains(&channel))
        && !value.zapped.contains(['{', '}'])
        && !value.focused.contains(['{', '}'])
}

/// Palette inputs resolved from the explicit controls or the saved colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostPaletteState {
    pub hue: f32,
    pub saturation: f32,
    pub secondary_delta: f32,
}

pub(crate) fn wrap_hue(value: f32) -> f32 {
    value - value.floor()
}

fn hue_saturation(color: Color, fallback: f32) -> (f32, f32) {
    let [point, ..] = theme_from_accent(color, ThemeScheme::System).points;
    let dx = point.position.x - 0.5;
    let dy = point.position.y - 0.5;
    let distance = dx.hypot(dy);
    let hue = if distance > 0.0 {
        wrap_hue(dy.atan2(dx) / TAU)
    } else {
        fallback
    };
    (hue, (distance * 2.0).clamp(0.0, 1.0))
}

/// Resolves palette inputs for both the chooser and compiled CSS.
#[must_use]
pub fn make_boost_palette(value: &BoostDraft) -> BoostPaletteState {
    if value.palette_set {
        return BoostPaletteState {
            hue: value.palette_hue,
            saturation: value.palette_distance,
            secondary_delta: value.secondary_rotation,
        };
    }
    let (hue, saturation) = if value.background.a() != 0 {
        hue_saturation(value.background, INITIAL_HUE)
    } else {
        (INITIAL_HUE, INITIAL_SATURATION)
    };
    let fallback = hue + SECONDARY_HUE_DELTA;
    let secondary = if value.foreground.a() != 0 {
        hue_saturation(value.foreground, fallback).0
    } else {
        fallback
    };
    BoostPaletteState {
        hue,
        saturation,
        secondary_delta: wrap_hue(secondary - hue),
    }
}

/// Compiles the draft even when disabled so the browser can re-enable it later.
#[must_use]
#[expect(
    clippy::let_underscore_must_use,
    reason = "fmt::Write into a String cannot fail"
)]
pub fn boost_css(value: &BoostDraft) -> String {
    const TEXT_TARGETS: &str = concat!(
        ":where(body,body *):not(svg,svg *,",
        ".google-symbols,gf-load-icon-font,mat-icon,.google-material-icons,.",
        "material-icons,.material-symbols-outlined,.fa,.fas,.far,.fab,",
        "[class*=\"icon\" i],[class*=\"material-symbols\" i])"
    );
    let mut css = value.css.clone();
    let scheme = match value.appearance {
        BoostAppearance::Site => None,
        BoostAppearance::Light => Some("light"),
        BoostAppearance::Dark => Some("dark"),
    };
    if let Some(scheme) = scheme {
        let _ = write!(css, "\n:root{{color-scheme:{scheme} !important;}}");
    }

    let palette = make_boost_palette(value);
    let has_accent = value.auto_theme && value.accent.a() != 0;
    let colored = value.color_enabled
        && (value.palette_set
            || value.background.a() != 0
            || value.foreground.a() != 0
            || has_accent);
    if colored || value.invert_colors {
        let hue = if has_accent {
            let [point, ..] = theme_from_accent(value.accent, ThemeScheme::System).points;
            (point.position.y - 0.5).atan2(point.position.x - 0.5) / TAU
        } else {
            palette.hue
        };
        let saturation = if value.auto_theme {
            1.0
        } else {
            palette.saturation
        };
        let seed = hsl(
            hue,
            (1.0 - value.saturation) * saturation,
            0.1 + 0.9 * value.brightness,
        );
        let contrast = if colored { 1.0 - value.contrast } else { 0.0 };
        let _ = write!(
            css,
            "\n:root{{--krypton-boost-palette:{} {} {} {:.8} {:.8} {} !important;}}\nhtml{{background-color:Canvas;}}",
            seed.r(),
            seed.g(),
            seed.b(),
            contrast,
            palette.secondary_delta * 360.0,
            u8::from(value.invert_colors)
        );
        if value.invert_colors {
            css.push_str(concat!(
                "\n:where(button,textarea,select,input:not([type=checkbox]):not([",
                "type=radio]):not([type=range]):not([type=color])){appearance:none !important;}"
            ));
        }
    }
    if let Some(family) = value.font.family() {
        let _ = write!(
            css,
            "\n{TEXT_TARGETS}{{font-family:\"{family}\" !important;}}"
        );
    }
    if value.size != 100 {
        let _ = write!(css, "\nhtml{{font-size:{}% !important;}}", value.size);
    }
    let case = match value.letter_case {
        BoostLetterCase::Site => None,
        BoostLetterCase::Uppercase => Some("uppercase"),
        BoostLetterCase::Lowercase => Some("lowercase"),
        BoostLetterCase::Capitalize => Some("capitalize"),
    };
    if let Some(case) = case {
        let _ = write!(css, "\n{TEXT_TARGETS}{{text-transform:{case} !important;}}");
    }
    if !value.zapped.is_empty() {
        let _ = write!(css, "\n{}{{display:none !important;}}", value.zapped);
    }
    if !value.focused.is_empty() {
        let selected = format!(":is({})", value.focused);
        let page = format!("html:has({selected})");
        let _ = write!(
            css,
            concat!(
                "\n{selected}{{width:100% !important;max-width:70vw !important;}}",
                "{page}{{overflow:auto !important;height:auto !important;}}",
                "{page} body{{display:flex !important;flex-direction:column !important;",
                "align-items:safe center !important;min-height:100vh !important;height:auto !important;",
                "overflow:visible !important;margin:0 !important;padding:48px 0 !important;}}",
                "{page} body *:has({selected}){{display:contents !important;}}",
                "{page} body *:not({selected},{selected} *,:has({selected})){{display:none !important;}}"
            ),
            selected = selected,
            page = page
        );
    }
    css
}

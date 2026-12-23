//! Build-time embedded icons, Library sprite strips, app icons, theme grain,
//! and manifest-referenced onboarding artwork, plus a zero-I/O GPUI
//! [`AssetSource`] ([`KrAssets`]).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::Appearance;

/// Supported chrome icon packs embedded from `assets/icons/packs/`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconPack {
    #[default]
    Fluent,
    Lucide,
    Phosphor,
    Tabler,
    Radix,
}

impl IconPack {
    /// Directory identifier matching `assets/icons/packs/manifest.json`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Fluent => "fluent",
            Self::Lucide => "lucide",
            Self::Phosphor => "phosphor",
            Self::Tabler => "tabler",
            Self::Radix => "radix",
        }
    }
}

/// Embedded SVG or PNG media for an onboarding/importer/search-provider entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingMedia {
    Svg(&'static str),
    Png(&'static [u8]),
}

impl OnboardingMedia {
    /// Raw bytes for GPUI image/SVG loading.
    #[must_use]
    pub const fn as_bytes(self) -> &'static [u8] {
        match self {
            Self::Svg(svg) => svg.as_bytes(),
            Self::Png(png) => png,
        }
    }
}

/// One manifest entry from `assets/icons/onboarding.json`, keyed strictly by
/// its data `id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardingArtwork {
    pub id: &'static str,
    pub file: &'static str,
    pub dark_file: Option<&'static str>,
    pub tint: bool,
    pub light: OnboardingMedia,
    pub dark: Option<OnboardingMedia>,
}

impl OnboardingArtwork {
    /// Selects the light or dark media variant for `appearance`.
    #[must_use]
    pub fn media_for(self, appearance: Appearance) -> OnboardingMedia {
        match appearance {
            Appearance::Dark => self.dark.unwrap_or(self.light),
            Appearance::Light => self.light,
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

/// Looks up an embedded SVG from `pack` by role/asset stem, falling back to
/// `IconPack::Fluent` when the pack omits that asset (matching
/// `assets/icons/packs/manifest.json`).
#[must_use]
pub fn icon_pack_svg(pack: IconPack, name: &str) -> Option<&'static str> {
    let key = format!("{}/{name}", pack.id());
    if let Some(svg) = lookup_str(ICON_PACK_SVGS, &key) {
        return Some(svg);
    }
    if pack != IconPack::Fluent {
        let fallback = format!("{}/{name}", IconPack::Fluent.id());
        return lookup_str(ICON_PACK_SVGS, &fallback);
    }
    None
}

/// Returns the [`KrAssets`] logical path for a pack icon role (`icons/packs/<pack>/<name>.svg`),
/// falling back to `IconPack::Fluent` when `pack` omits that role.
#[must_use]
pub fn icon_pack_asset_path(pack: IconPack, name: &str) -> Option<SharedString> {
    let key = format!("{}/{name}", pack.id());
    if lookup_str(ICON_PACK_SVGS, &key).is_some() {
        return Some(SharedString::from(format!("icons/packs/{key}.svg")));
    }
    if pack != IconPack::Fluent {
        let fallback = format!("{}/{name}", IconPack::Fluent.id());
        if lookup_str(ICON_PACK_SVGS, &fallback).is_some() {
            return Some(SharedString::from(format!("icons/packs/{fallback}.svg")));
        }
    }
    None
}

/// Returns the [`KrAssets`] logical path for a pack icon's two-tone accent
/// sub-layer (`icons/packs-accent/<pack>/<name>.svg`), if defined for the
/// resolved pack (respecting Fluent fallback when `pack` omits the role).
#[must_use]
pub fn icon_pack_accent_path(pack: IconPack, name: &str) -> Option<SharedString> {
    let key = format!("{}/{name}", pack.id());
    if lookup_str(ICON_PACK_SVGS, &key).is_some() {
        return lookup_str(ICON_PACK_ACCENT_SVGS, &key)
            .map(|_| SharedString::from(format!("icons/packs-accent/{key}.svg")));
    }
    if pack != IconPack::Fluent {
        let fallback = format!("{}/{name}", IconPack::Fluent.id());
        if lookup_str(ICON_PACK_SVGS, &fallback).is_some() {
            return lookup_str(ICON_PACK_ACCENT_SVGS, &fallback)
                .map(|_| SharedString::from(format!("icons/packs-accent/{fallback}.svg")));
        }
    }
    None
}

/// Looks up a standalone chrome/boost/media/privacy SVG (`assets/icons/<name>.svg`).
#[must_use]
pub fn standalone_svg(name: &str) -> Option<&'static str> {
    lookup_str(STANDALONE_SVGS, name)
}

/// Looks up an animated Library sprite strip SVG (`assets/icons/library/<name>.svg`).
#[must_use]
pub fn library_sprite_svg(name: &str) -> Option<&'static str> {
    lookup_str(LIBRARY_SPRITE_SVGS, name)
}

/// Looks up one of Krypton's ten app icon colour variants (`assets/browser-icons/<name>.png`).
#[must_use]
pub fn browser_icon_png(name: &str) -> Option<&'static [u8]> {
    lookup_bytes(BROWSER_ICON_PNGS, name)
}

/// Returns the embedded hard-light theme grain PNG (`assets/textures/grain-bg.png`).
#[must_use]
pub const fn grain_texture_png() -> &'static [u8] {
    GRAIN_TEXTURE_PNG
}

/// Returns the theme grain as premultiplied BGRA pixels with their width and
/// height (`assets/textures/grain-bg.bgra`, generated from the PNG by
/// `tools/gen_theme_grain.py`). Rows are `width * 4` bytes.
#[must_use]
pub const fn grain_pixels_bgra() -> (&'static [u8], u32, u32) {
    (GRAIN_PIXELS_BGRA, GRAIN_WIDTH, GRAIN_HEIGHT)
}

/// Looks up manifest-referenced onboarding/importer/search-provider artwork by
/// its manifest `id` string (matching `kr_core`'s `OnboardingIconId`).
#[must_use]
pub fn onboarding_artwork(id: &str) -> Option<&'static OnboardingArtwork> {
    ONBOARDING_ARTWORK
        .binary_search_by_key(&id, |entry| entry.id)
        .ok()
        .and_then(|index| ONBOARDING_ARTWORK.get(index))
}

/// Zero-I/O GPUI [`AssetSource`] serving every embedded icon, sprite strip,
/// onboarding asset, app icon, and texture by logical asset path:
/// - `icons/<name>.svg`
/// - `icons/library/<name>.svg`
/// - `icons/packs/<pack>/<name>.svg`
/// - `icons/<manifest relative path>` (e.g. `icons/onboarding/...`, `icons/browsers/...`)
/// - `browser-icons/<name>.png`
/// - `textures/grain-bg.png`
/// - `textures/theme-dial-grain.png`
#[derive(Clone, Copy, Debug, Default)]
pub struct KrAssets;

impl AssetSource for KrAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "textures/grain-bg.png" {
            return Ok(Some(Cow::Borrowed(GRAIN_TEXTURE_PNG)));
        }
        if path == "textures/theme-dial-grain.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../assets/textures/theme-dial-grain.png"
            ))));
        }
        if path == "textures/boost-palette.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../assets/textures/boost-palette.png"
            ))));
        }
        if let Some(rest) = path.strip_prefix("browser-icons/")
            && let Some(stem) = rest.strip_suffix(".png")
        {
            return Ok(browser_icon_png(stem).map(Cow::Borrowed));
        }
        if let Some(rest) = path.strip_prefix("icons/packs-accent/")
            && let Some(key) = rest.strip_suffix(".svg")
        {
            return Ok(lookup_str(ICON_PACK_ACCENT_SVGS, key).map(|s| Cow::Borrowed(s.as_bytes())));
        }
        if let Some(rest) = path.strip_prefix("icons/packs/")
            && let Some(key) = rest.strip_suffix(".svg")
        {
            return Ok(lookup_str(ICON_PACK_SVGS, key).map(|s| Cow::Borrowed(s.as_bytes())));
        }
        if let Some(rest) = path.strip_prefix("icons/library/")
            && let Some(stem) = rest.strip_suffix(".svg")
        {
            return Ok(library_sprite_svg(stem).map(|s| Cow::Borrowed(s.as_bytes())));
        }
        if let Some(rest) = path.strip_prefix("icons/") {
            if !rest.contains('/')
                && let Some(stem) = rest.strip_suffix(".svg")
            {
                return Ok(standalone_svg(stem).map(|s| Cow::Borrowed(s.as_bytes())));
            }
            for entry in ONBOARDING_ARTWORK {
                if entry.file == rest {
                    return Ok(Some(Cow::Borrowed(entry.light.as_bytes())));
                }
                if entry.dark_file == Some(rest)
                    && let Some(dark) = entry.dark
                {
                    return Ok(Some(Cow::Borrowed(dark.as_bytes())));
                }
            }
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = Vec::new();
        match path {
            "icons" | "icons/" => {
                for &(name, _) in STANDALONE_SVGS {
                    out.push(SharedString::from(format!("icons/{name}.svg")));
                }
            }
            "icons/library" | "icons/library/" => {
                for &(name, _) in LIBRARY_SPRITE_SVGS {
                    out.push(SharedString::from(format!("icons/library/{name}.svg")));
                }
            }
            "browser-icons" | "browser-icons/" => {
                for &(name, _) in BROWSER_ICON_PNGS {
                    out.push(SharedString::from(format!("browser-icons/{name}.png")));
                }
            }
            "textures" | "textures/" => {
                out.push(SharedString::new_static("textures/grain-bg.png"));
            }
            _ => {}
        }
        Ok(out)
    }
}

fn lookup_str(table: &'static [(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .and_then(|index| table.get(index).map(|&(_, value)| value))
}

fn lookup_bytes(
    table: &'static [(&'static str, &'static [u8])],
    key: &str,
) -> Option<&'static [u8]> {
    table
        .binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .and_then(|index| table.get(index).map(|&(_, value)| value))
}

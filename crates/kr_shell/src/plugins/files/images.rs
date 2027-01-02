//! Local raster images are decoded before a plugin can be enabled.

use std::collections::{BTreeMap, BTreeSet};

use gpui::{Image, ImageFormat, SvgRenderer};
use kr_core::plugin::manifest::{MAX_ASSET_BYTES, Problem, valid_asset};

use crate::plugins::{DraftAsset, catalog::Assets};

pub(super) const MAX_ASSETS: usize = 8;

pub(super) fn decode(
    assets: &[DraftAsset],
    requested: &BTreeSet<&str>,
    renderer: &SvgRenderer,
) -> Result<Assets, Vec<Problem>> {
    let mut problems = Vec::new();
    let mut decoded = BTreeMap::new();
    if assets.len() > MAX_ASSETS || requested.len() > MAX_ASSETS {
        Problem::push(
            &mut problems,
            "assets",
            "Too many images",
            "at most eight images",
        );
    }
    for (index, asset) in assets.iter().take(MAX_ASSETS).enumerate() {
        let path = format!("assets[{index}]");
        if !valid_asset(&asset.name)
            || !requested.contains(asset.name.as_str())
            || decoded.contains_key(&asset.name)
        {
            Problem::push(
                &mut problems,
                &path,
                "Invalid, unused or duplicate asset",
                "a referenced PNG filename",
            );
            continue;
        }
        if !png_size_is_bounded(&asset.bytes) {
            Problem::push(
                &mut problems,
                &path,
                "Invalid image or image too large",
                "a PNG at most 128 KiB and 256 by 256 pixels",
            );
            continue;
        }
        let image = Image::from_bytes(ImageFormat::Png, asset.bytes.clone());
        match image.to_image_data(renderer.clone()) {
            Ok(image) => {
                decoded.insert(asset.name.clone(), image);
            }
            Err(_) => Problem::push(
                &mut problems,
                &path,
                "Image could not be decoded",
                "a valid PNG",
            ),
        }
    }
    for name in requested {
        if !decoded.contains_key(*name) {
            Problem::push(
                &mut problems,
                &format!("assets.{name}"),
                "Referenced image unavailable",
                "a local PNG",
            );
        }
    }
    if problems.is_empty() {
        Ok(decoded)
    } else {
        Err(problems)
    }
}

fn png_size_is_bounded(bytes: &[u8]) -> bool {
    if bytes.len() > MAX_ASSET_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") {
        return false;
    }
    let dimension = |offset| {
        bytes
            .get(offset..offset + 4)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .map(u32::from_be_bytes)
            .is_some_and(|side| (1..=256).contains(&side))
    };
    dimension(16) && dimension(20)
}

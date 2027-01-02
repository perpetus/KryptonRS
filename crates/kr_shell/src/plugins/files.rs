//! Bounded profile and draft I/O, called by the background executor.

mod images;
mod state;

pub(super) use state::{
    begin_launch, clean_launch, read_preferences, save_preferences, write_draft,
};

use std::{
    fs::{self, File},
    io::{self, Read as _},
    path::Path,
    sync::Arc,
};

use kr_core::plugin::{
    manifest::{self, MAX_ASSET_BYTES, MAX_BYTES, Manifest, Problem},
    view::NodeKind,
};

use super::{
    DraftAsset,
    catalog::{Catalog, Fault, Plugin, Source},
};

const MAX_PLUGINS: usize = 48;

pub(super) fn load(folder: &Path, renderer: &gpui::SvgRenderer) -> io::Result<Catalog> {
    fs::create_dir_all(folder)?;
    let mut catalog = Catalog::default();
    for item in fs::read_dir(folder)?.take(MAX_PLUGINS * 4).flatten() {
        if catalog.plugins.len() + catalog.faults.len() >= MAX_PLUGINS {
            break;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !item.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let plugin = read_folder(&item.path(), renderer);
        insert(&mut catalog, name, plugin);
    }
    // AI-owned bundles live outside the scan of exported local folders.
    let drafts_folder = folder.join(".krypton-ai");
    if fs::symlink_metadata(&drafts_folder).is_ok_and(|meta| meta.file_type().is_dir())
        && let Ok(drafts) = fs::read_dir(drafts_folder)
    {
        for item in drafts.take(MAX_PLUGINS).flatten() {
            if !item.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || !item
                    .path()
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("draft"))
            {
                continue;
            }
            let plugin = state::read_draft(&item.path())
                .and_then(|(json, assets)| validate_draft(json, assets, renderer));
            insert(&mut catalog, name, plugin);
        }
    }
    Ok(catalog)
}

fn insert(catalog: &mut Catalog, name: String, incoming: Result<Plugin, Vec<Problem>>) {
    match incoming {
        Ok(plugin) => {
            let id = plugin.manifest.id.clone();
            if catalog.conflicts.contains(&id) {
                return;
            }
            if let std::collections::btree_map::Entry::Vacant(entry) =
                catalog.plugins.entry(id.clone())
            {
                entry.insert(Arc::new(plugin));
            } else {
                catalog.plugins.remove(&id);
                catalog.conflicts.insert(id);
                catalog.faults.push(Fault {
                    name,
                    problems: problem("id", "Duplicate plugin ID", "a unique ID"),
                });
            }
        }
        Err(problems) => catalog.faults.push(Fault { name, problems }),
    }
}

fn read_folder(folder: &Path, renderer: &gpui::SvgRenderer) -> Result<Plugin, Vec<Problem>> {
    let json = read_limited(&folder.join("plugin.json"), MAX_BYTES)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| {
            problem(
                "plugin.json",
                "Manifest could not be read",
                "a local UTF-8 file up to 64 KiB",
            )
        })?;
    let manifest = parse(&json)?;
    let mut assets = Vec::new();
    for name in asset_names(&manifest) {
        if let Ok(bytes) = read_limited(&folder.join(name), MAX_ASSET_BYTES) {
            assets.push(DraftAsset {
                name: name.to_owned(),
                bytes,
            });
        }
    }
    finish(manifest, json, assets, Source::Folder, renderer)
}

pub(super) fn validate_draft(
    json: String,
    assets: Vec<DraftAsset>,
    renderer: &gpui::SvgRenderer,
) -> Result<Plugin, Vec<Problem>> {
    let manifest = parse(&json)?;
    finish(manifest, json, assets, Source::Ai, renderer)
}

fn parse(json: &str) -> Result<Manifest, Vec<Problem>> {
    if json.len() > MAX_BYTES {
        return Err(problem(
            "plugin.json",
            "Manifest is too large",
            "at most 64 KiB",
        ));
    }
    manifest::validate(&super::json::read(json)?)
}

fn finish(
    manifest: Manifest,
    json: String,
    assets: Vec<DraftAsset>,
    source: Source,
    renderer: &gpui::SvgRenderer,
) -> Result<Plugin, Vec<Problem>> {
    let decoded = images::decode(&assets, &asset_names(&manifest), renderer)?;
    Ok(Plugin {
        manifest,
        assets: decoded,
        source,
        json,
        original_assets: assets,
    })
}

fn asset_names(manifest: &Manifest) -> std::collections::BTreeSet<&str> {
    let mut assets = std::collections::BTreeSet::new();
    for contribution in &manifest.slots {
        contribution.view.visit(&mut |node| {
            if let NodeKind::Image { asset, .. } = &node.kind {
                assets.insert(asset.as_str());
            }
        });
    }
    assets
}

pub(super) fn problem(path: &str, message: &'static str, expected: &str) -> Vec<Problem> {
    vec![Problem {
        path: path.into(),
        message,
        expected: expected.into(),
    }]
}

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

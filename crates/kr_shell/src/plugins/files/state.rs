//! Private profile state, atomic AI bundles and a bounded startup crash marker.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{self, Cursor, Read as _, Write as _},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use kr_core::plugin::manifest::{MAX_ASSET_BYTES, MAX_BYTES, Problem};

use super::{images::MAX_ASSETS, problem, read_limited};
use crate::plugins::{
    DraftAsset,
    catalog::{Plugin, Preferences},
};

pub(in crate::plugins) fn read_preferences(folder: &Path) -> Preferences {
    let Ok(bytes) = read_limited(&folder.join(".krypton-permissions"), MAX_BYTES) else {
        return Preferences::default();
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Preferences::default();
    };
    let mut lines = text.lines();
    let enabled = lines.next() == Some("enabled");
    let selected_look = lines
        .next()
        .filter(|line| !line.is_empty())
        .map(str::to_owned);
    let mut grants = BTreeMap::new();
    let mut paused = BTreeSet::new();
    for line in lines {
        let mut fields = line.split('\t');
        if let (Some(id), Some(state)) = (fields.next(), fields.next()) {
            if state == "off" {
                paused.insert(id.to_owned());
            }
            grants.insert(
                id.to_owned(),
                fields.map(str::to_owned).collect::<BTreeSet<_>>(),
            );
        }
    }
    Preferences {
        enabled,
        selected_look,
        paused,
        grants,
    }
}

pub(in crate::plugins) fn save_preferences(folder: &Path, prefs: &Preferences) -> io::Result<()> {
    let mut text = if prefs.enabled {
        "enabled\n"
    } else {
        "disabled\n"
    }
    .to_owned();
    text.push_str(prefs.selected_look.as_deref().unwrap_or_default());
    text.push('\n');
    for (id, granted) in &prefs.grants {
        text.push_str(id);
        text.push_str(if prefs.paused.contains(id) {
            "\toff"
        } else {
            "\ton"
        });
        for capability in granted {
            text.push('\t');
            text.push_str(capability);
        }
        text.push('\n');
    }
    atomic_write(folder, ".krypton-permissions", text.as_bytes())
}

pub(in crate::plugins) fn begin_launch(folder: &Path) -> io::Result<bool> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    let marker = folder.join(".krypton-startup");
    let previous = read_limited(&marker, 80).ok().and_then(|bytes| {
        let stamp = std::str::from_utf8(&bytes).ok()?;
        let (started, strikes) = stamp.split_once(' ')?;
        Some((started.parse::<u64>().ok()?, strikes.parse::<u8>().ok()?))
    });
    // While a launch remains pending, its previous strikes are carried into the next launch.
    let strikes = previous
        .filter(|(started, _)| now.saturating_sub(*started) < 60)
        .map_or(0, |(_, strikes)| strikes.saturating_add(1));
    atomic_write(
        folder,
        ".krypton-startup",
        format!("{now} {strikes}").as_bytes(),
    )?;
    Ok(strikes >= 2)
}

pub(in crate::plugins) fn clean_launch(folder: &Path) {
    let _removed = fs::remove_file(folder.join(".krypton-startup"));
}

pub(in crate::plugins) fn write_draft(folder: &Path, plugin: &Plugin) -> io::Result<()> {
    let folder = folder.join(".krypton-ai");
    fs::create_dir_all(&folder)?;
    if !fs::symlink_metadata(&folder)?.file_type().is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bundle = Vec::new();
    append_part(&mut bundle, plugin.json.as_bytes())?;
    for asset in &plugin.original_assets {
        append_part(&mut bundle, asset.name.as_bytes())?;
        append_part(&mut bundle, &asset.bytes)?;
    }
    atomic_write(&folder, &format!("{}.draft", plugin.manifest.id), &bundle)
}

fn append_part(bundle: &mut Vec<u8>, part: &[u8]) -> io::Result<()> {
    let size = u32::try_from(part.len()).map_err(io::Error::other)?;
    bundle.extend_from_slice(&size.to_le_bytes());
    bundle.extend_from_slice(part);
    Ok(())
}

pub(super) fn read_draft(path: &Path) -> Result<(String, Vec<DraftAsset>), Vec<Problem>> {
    decode_draft(path).map_err(|_| {
        problem(
            "plugin.json",
            "Draft bundle could not be read",
            "an intact local AI draft",
        )
    })
}

fn decode_draft(path: &Path) -> io::Result<(String, Vec<DraftAsset>)> {
    const MAX_BUNDLE: usize = MAX_BYTES + MAX_ASSETS * (MAX_ASSET_BYTES + 90) + 4;
    let bytes = read_limited(path, MAX_BUNDLE)?;
    let mut input = Cursor::new(bytes.as_slice());
    let json = String::from_utf8(part(&mut input, MAX_BYTES)?).map_err(io::Error::other)?;
    let mut assets = Vec::new();
    while input.position() < bytes.len() as u64 {
        if assets.len() == MAX_ASSETS {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let name = String::from_utf8(part(&mut input, 80)?).map_err(io::Error::other)?;
        let bytes = part(&mut input, MAX_ASSET_BYTES)?;
        assets.push(DraftAsset { name, bytes });
    }
    Ok((json, assets))
}

fn part(input: &mut Cursor<&[u8]>, max: usize) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    if size > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn atomic_write(folder: &Path, name: &str, payload: &[u8]) -> io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let serial = WRITES.fetch_add(1, Ordering::Relaxed);
    let temporary = folder.join(format!(".{name}.{}.{serial}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = file.write_all(payload).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temporary, folder.join(name)));
    if result.is_err() {
        let _removed = fs::remove_file(temporary);
    }
    result
}

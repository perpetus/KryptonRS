//! Embed Windows activation manifests and verify the GPUI patch series.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "Cargo reads build script diagnostics"
)]

use std::{
    env,
    error::Error,
    io,
    path::{Path, PathBuf},
};

use kr_gpui_patches::{EDIT_BRANCH, Layout, State};

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let embed = env::var_os("CARGO_FEATURE_EMBED_SHELL").is_some();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        && env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref() == Ok("64")
    {
        // Resource 2 is the DLL activation context. The DLL needs its own
        // Common Controls binding even when loaded outside the usual host.
        embed_manifest(
            "rustc-link-arg-cdylib",
            2,
            &root.join("krypton_ui.manifest"),
        );
        if embed {
            embed_manifest(
                "rustc-link-arg-bin=kr_embed_spike",
                1,
                &root.join("kr_embed_spike.manifest"),
            );
        }
    }
    let supported_target = matches!(
        env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows" | "linux" | "macos")
    ) && env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref() == Ok("64");
    if !embed || !supported_target {
        return Ok(());
    }
    let layout = Layout::new(root.join("../.."));
    println!("cargo::rerun-if-changed={}", layout.series_file().display());
    println!("cargo::rerun-if-changed={}", layout.head_file()?.display());
    let series = layout.series()?;
    for patch in &series {
        println!("cargo::rerun-if-changed={}", patch.display());
    }
    for file in Layout::touched_paths(&series)? {
        println!(
            "cargo::rerun-if-changed={}",
            layout.gpui.join(file).display()
        );
    }
    if layout.branch()?.as_deref() == Some(EDIT_BRANCH) {
        println!("cargo::warning=building the GPUI patches from the edit branch");
        return Ok(());
    }
    let index = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo did not set OUT_DIR"))?,
    )
    .join("gpui-series.index");
    if series.is_empty() || layout.state(&series, &index)? != State::Applied {
        return Err(io::Error::other(
            "the GPUI series must be applied; run cargo xtask gpui check",
        )
        .into());
    }
    Ok(())
}

fn embed_manifest(target: &str, resource: u8, path: &Path) {
    println!("cargo::rerun-if-changed={}", path.display());
    println!("cargo::{target}=/MANIFEST:EMBED,ID={resource}");
    println!("cargo::{target}=/MANIFESTUAC:NO");
    println!("cargo::{target}=/MANIFESTINPUT:{}", path.display());
}

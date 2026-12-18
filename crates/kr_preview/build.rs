//! Stops the build when the GPUI patch series isn't applied to
//! `third_party/gpui`: without it the preview builds but behaves differently.
//!
//! While `cargo xtask gpui edit` has the submodule on its edit branch, the
//! working tree is the series in progress, so the build goes ahead with a
//! warning instead.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "cargo reads build directives on stdout and diagnostic errors on stderr"
)]

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kr_gpui_patches::{EDIT_BRANCH, Layout, State};

fn main() -> ExitCode {
    let layout = Layout::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    println!("cargo::rerun-if-changed={}", layout.series_file().display());
    match check(&layout) {
        Ok(Verdict::Applied) => ExitCode::SUCCESS,
        Ok(Verdict::Editing) => {
            println!(
                "cargo::warning=third_party/gpui is on the {EDIT_BRANCH} edit branch; \
                 building its patches in progress, not the exported series"
            );
            ExitCode::SUCCESS
        }
        Ok(Verdict::NotApplied) => {
            eprintln!(
                "the GPUI patch series isn't applied to third_party/gpui; \
                 run `cargo xtask gpui check`, then `cargo xtask gpui apply`"
            );
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("can't check the GPUI patch series: {error}");
            ExitCode::FAILURE
        }
    }
}

enum Verdict {
    Applied,
    Editing,
    NotApplied,
}

fn check(layout: &Layout) -> kr_gpui_patches::Result<Verdict> {
    // Check again when `edit` or `export` switches the submodule's branch.
    println!("cargo::rerun-if-changed={}", layout.head_file()?.display());
    let series = layout.series()?;
    for patch in &series {
        println!("cargo::rerun-if-changed={}", patch.display());
    }
    // Check again whenever a file the series touches changes.
    for path in Layout::touched_paths(&series)? {
        println!(
            "cargo::rerun-if-changed={}",
            layout.gpui.join(path).display()
        );
    }
    if layout.branch()?.as_deref() == Some(EDIT_BRANCH) {
        return Ok(Verdict::Editing);
    }
    if series.is_empty() {
        return Ok(Verdict::Applied);
    }
    let Some(out_dir) = env::var_os("OUT_DIR").map(PathBuf::from) else {
        return Ok(Verdict::NotApplied);
    };
    Ok(
        match layout.state(&series, &out_dir.join("gpui-series.index"))? {
            State::Applied => Verdict::Applied,
            State::Unapplied | State::Conflicting => Verdict::NotApplied,
        },
    )
}

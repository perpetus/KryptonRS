//! Embeds every Fluent file under `assets/i18n/<locale>/`, so the app ships
//! its text without reading files at run time.

#![allow(
    clippy::print_stdout,
    reason = "cargo reads its directives from stdout"
)]

use std::{
    env,
    error::Error,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

const ENGLISH: &str = "en-US";

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let root = manifest.join("..").join("..").join("assets").join("i18n");
    println!("cargo:rerun-if-changed={}", root.display());

    let mut locales = folders(&root)?;
    // English comes first: it carries every message and is the fallback.
    locales.sort_by_key(|(tag, _)| (tag != ENGLISH, tag.clone()));
    if locales.first().is_none_or(|(tag, _)| tag != ENGLISH) {
        return Err(io::Error::other(format!("assets/i18n/{ENGLISH} must exist")).into());
    }

    let mut entries = String::new();
    for (tag, folder) in &locales {
        println!("cargo:rerun-if-changed={}", folder.display());
        let mut sources = String::new();
        for file in ftl_files(folder)? {
            println!("cargo:rerun-if-changed={}", file.display());
            let name = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| io::Error::other("Fluent file names must be UTF-8"))?;
            writeln!(
                sources,
                "        ({name:?}, include_str!({:?})),",
                file.display()
            )?;
        }
        writeln!(
            entries,
            "    Locale {{ tag: {tag:?}, sources: &[\n{sources}    ] }},"
        )?;
    }

    let count = locales.len();
    let code = format!(
        "pub(crate) const LOCALE_COUNT: usize = {count};\n\
         pub(crate) static LOCALES: [Locale; LOCALE_COUNT] = [\n{entries}];\n"
    );
    let out = PathBuf::from(env::var("OUT_DIR")?).join("locales.rs");
    fs::write(out, code)?;
    Ok(())
}

/// Each locale folder, with its tag.
fn folders(root: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    Ok(fs::read_dir(root)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
        .collect())
}

/// The folder's Fluent files, in name order so builds are reproducible.
fn ftl_files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "ftl"))
        .collect();
    files.sort();
    Ok(files)
}

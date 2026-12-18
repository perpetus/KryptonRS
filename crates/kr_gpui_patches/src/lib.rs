//! The GPUI patch series: KryptonRS's changes to the pinned `third_party/gpui`,
//! kept as `git format-patch` files under `patches/gpui` and listed, in order,
//! in `patches/gpui/series`.
//!
//! `cargo xtask gpui` manages the series, and `kr_preview`'s build script uses
//! [`Layout::state`] to stop a build whose submodule doesn't have it applied.
//!
//! The state comes from what the series produces, not from
//! `git apply --check`: a check of several patches tests each one against the
//! unpatched tree, so a patch whose context includes lines an earlier patch
//! changed always fails it, although a real apply succeeds.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the series stands against the submodule's working tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Applied,
    Unapplied,
    /// Partly applied, or other changes in the files the series touches.
    Conflicting,
}

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The local submodule branch `cargo xtask gpui edit` creates and `export`
/// removes. While it's checked out, the working tree is the series in
/// progress, not the series on disk.
pub const EDIT_BRANCH: &str = "kryptonrs-patches";

/// The repository's paths for the submodule and its series.
pub struct Layout {
    pub root: PathBuf,
    pub gpui: PathBuf,
    pub patches: PathBuf,
}

impl Layout {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            gpui: root.join("third_party").join("gpui"),
            patches: root.join("patches").join("gpui"),
            root,
        }
    }

    #[must_use]
    pub fn series_file(&self) -> PathBuf {
        self.patches.join("series")
    }

    /// The patch files listed in `series`, in order. No `series` file means
    /// no patches.
    pub fn series(&self) -> Result<Vec<PathBuf>> {
        let text = match fs::read_to_string(self.series_file()) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|name| self.patches.join(name))
            .collect())
    }

    /// The submodule paths the series touches, relative to `third_party/gpui`.
    pub fn touched_paths(series: &[PathBuf]) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        for patch in series {
            let diff = fs::read_to_string(patch)?;
            for line in diff.lines() {
                let path = line
                    .strip_prefix("--- a/")
                    .or_else(|| line.strip_prefix("+++ b/"));
                if let Some(path) = path
                    && !paths.iter().any(|known| known == path)
                {
                    paths.push(path.to_owned());
                }
            }
        }
        Ok(paths)
    }

    /// The submodule's current branch, or `None` when its HEAD is detached.
    pub fn branch(&self) -> Result<Option<String>> {
        let branch = git(&self.gpui, ["branch", "--show-current"], None)?;
        Ok((!branch.is_empty()).then_some(branch))
    }

    /// The submodule's `HEAD` file, which changes when `edit` or `export`
    /// switches branches.
    pub fn head_file(&self) -> Result<PathBuf> {
        let git_dir = git(&self.gpui, ["rev-parse", "--absolute-git-dir"], None)?;
        Ok(PathBuf::from(git_dir).join("HEAD"))
    }

    /// The commit the superproject pins the submodule to.
    pub fn pinned(&self) -> Result<String> {
        let entry = git(
            &self.root,
            ["ls-files", "--stage", "third_party/gpui"],
            None,
        )?;
        match entry.split_whitespace().nth(1) {
            Some(commit) => Ok(commit.to_owned()),
            None => Err(Error(
                "third_party/gpui isn't a submodule of this repository".to_owned(),
            )),
        }
    }

    /// Compares the files the series touches with the pinned commit before
    /// and after the series. `scratch_index` is a path git may use as a
    /// throwaway index; it's removed afterwards.
    pub fn state(&self, series: &[PathBuf], scratch_index: &Path) -> Result<State> {
        let pinned = self.pinned()?;
        let changes = self.series_changes(series, &pinned, scratch_index);
        // A leftover index is harmless, so a failed removal isn't an error.
        drop(fs::remove_file(scratch_index));
        let changes = changes?;

        let present: Vec<&str> = changes
            .iter()
            .map(|change| change.path.as_str())
            .filter(|path| self.gpui.join(path).is_file())
            .collect();
        let hashes = if present.is_empty() {
            String::new()
        } else {
            let mut args = vec!["hash-object", "--"];
            args.extend(&present);
            git(&self.gpui, args, None)?
        };
        let current: HashMap<&str, &str> = present.iter().copied().zip(hashes.lines()).collect();

        let matches =
            |blob: &Option<String>, path: &str| blob.as_deref() == current.get(path).copied();
        Ok(
            if changes
                .iter()
                .all(|change| matches(&change.after, &change.path))
            {
                State::Applied
            } else if changes
                .iter()
                .all(|change| matches(&change.before, &change.path))
            {
                State::Unapplied
            } else {
                State::Conflicting
            },
        )
    }

    /// Applies the series, patch by patch, to a scratch index holding the
    /// pinned tree, and lists each file it changes with its blob before and
    /// after.
    fn series_changes(
        &self,
        series: &[PathBuf],
        pinned: &str,
        index: &Path,
    ) -> Result<Vec<Change>> {
        drop(fs::remove_file(index));
        git(&self.gpui, ["read-tree", pinned], Some(index))?;
        for patch in series {
            git(
                &self.gpui,
                [
                    OsStr::new("apply"),
                    OsStr::new("--cached"),
                    patch.as_os_str(),
                ],
                Some(index),
            )
            .map_err(|error| {
                Error(format!(
                    "{} doesn't apply to the pinned commit after the patches before it:\n{error}",
                    patch.display()
                ))
            })?;
        }
        let diff = git(
            &self.gpui,
            ["diff-index", "--cached", "--no-renames", "-z", pinned],
            Some(index),
        )?;
        parse_diff_index(&diff)
    }
}

/// One file the series changes. `None` means the file doesn't exist on that
/// side.
struct Change {
    path: String,
    before: Option<String>,
    after: Option<String>,
}

/// Parses `git diff-index -z`: `:<mode> <mode> <blob> <blob> <status>`, then
/// the path, each ended by NUL.
fn parse_diff_index(output: &str) -> Result<Vec<Change>> {
    let blob = |id: &str| (!id.bytes().all(|byte| byte == b'0')).then(|| id.to_owned());
    let mut fields = output.split('\0').filter(|field| !field.is_empty());
    let mut changes = Vec::new();
    while let Some(meta) = fields.next() {
        let mut parts = meta.trim_start_matches(':').split(' ');
        let (Some(before), Some(after), Some(path)) = (parts.nth(2), parts.next(), fields.next())
        else {
            return Err(Error(format!("unexpected `git diff-index` output: {meta}")));
        };
        changes.push(Change {
            path: path.to_owned(),
            before: blob(before),
            after: blob(after),
        });
    }
    Ok(changes)
}

/// Runs git in `dir`, optionally against another index, and returns its
/// standard output without the trailing newline.
fn git<I, S>(dir: &Path, args: I, index: Option<&Path>) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(&args);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let output = command.output()?;
    if output.status.success() {
        let mut stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        stdout.truncate(stdout.trim_end_matches(['\n', '\r']).len());
        Ok(stdout)
    } else {
        Err(Error(format!(
            "git {} failed:\n{}",
            args.first()
                .map_or_default(|arg| arg.as_ref().to_string_lossy().into_owned()),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

//! Repository tasks: `cargo xtask <task>`.
//!
//! GPUI is a submodule pinned to an upstream commit. KryptonRS's changes to it
//! live in this repository as a patch series under `patches/gpui`, applied to
//! the submodule's working tree.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool reports its results and errors to the terminal"
)]

mod abi;
mod plugin_schema;
mod winappsdk;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use kr_gpui_patches::{EDIT_BRANCH, Layout, State};

const USAGE: &str = "\
usage: cargo xtask <task> <command>

gpui commands:
  gpui check                  report whether the patch series is applied (exit 1 if not)
  gpui apply                  apply the series to third_party/gpui
  gpui unapply                take the series back off
  gpui edit                   turn the series into commits on a local branch, to change it
  gpui export                 write that branch's commits back as the series, then apply it

plugin-schema [--check]      generate or check the plugin schema and drafting guide

abi commands:
  abi bindgen                 regenerate the checked-in Krypton UI ABI types

winappsdk commands:
  winappsdk fetch             download and SHA-256 verify pinned WinAppSDK 2.7.0 NuGet packages
  winappsdk bindgen           regenerate checked-in WinAppSDK bindings in kr_platform_win
  winappsdk stage [--release] stage Microsoft.WindowsAppRuntime.Bootstrap.dll next to binaries";

const SERIES_HEADER: &str = "\
# GPUI patches, applied in this order to the pinned third_party/gpui.
# Written by `cargo xtask gpui export`; change them through `edit`.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match arg_refs.as_slice() {
        ["gpui", command] => Repo::locate().and_then(|repo| repo.run(command)),
        ["plugin-schema"] => {
            Repo::locate().and_then(|repo| plugin_schema::generate(&repo.layout.root, false))
        }
        ["plugin-schema", "--check"] => {
            Repo::locate().and_then(|repo| plugin_schema::generate(&repo.layout.root, true))
        }
        ["abi", "bindgen"] => Repo::locate().and_then(|repo| abi::generate(&repo.layout.root)),
        ["winappsdk", rest @ ..] => {
            Repo::locate().and_then(|repo| winappsdk::run(&repo.layout.root, rest))
        }
        _ => Err(Error::Usage),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Usage) => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
        Err(Error::NotApplied) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

pub(crate) enum Error {
    Usage,
    /// `check` found the series not applied; it has already said why.
    NotApplied,
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => f.write_str(USAGE),
            Self::NotApplied => f.write_str("the GPUI patch series isn't applied"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<kr_gpui_patches::Error> for Error {
    fn from(error: kr_gpui_patches::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Failed(message.into()))
}

struct Repo {
    layout: Layout,
}

impl Repo {
    fn locate() -> Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or_else(|| Error::Failed("xtask has no repository root".into()))?;
        Ok(Self {
            layout: Layout::new(root),
        })
    }

    fn run(&self, command: &str) -> Result<()> {
        match command {
            "check" => self.check(),
            "apply" => self.apply(),
            "unapply" => self.unapply(),
            "edit" => self.edit(),
            "export" => self.export(),
            _ => Err(Error::Usage),
        }
    }

    fn check(&self) -> Result<()> {
        let series = self.series()?;
        let pinned = self.pinned()?;
        let head = self.head()?;
        println!("pinned  {pinned}");
        if head != pinned {
            match self.branch()? {
                Some(branch) if branch == EDIT_BRANCH => {
                    println!("editing on branch {EDIT_BRANCH} at {head}");
                }
                _ => println!("HEAD    {head} (not the pinned commit)"),
            }
        }
        println!("patches {}", series.len());
        if series.is_empty() {
            return Ok(());
        }
        match self.state(&series)? {
            State::Applied => {
                println!("state   applied");
                Ok(())
            }
            State::Unapplied => {
                println!("state   not applied; run `cargo xtask gpui apply`");
                Err(Error::NotApplied)
            }
            State::Conflicting => {
                println!("state   conflicting: partly applied, or other changes in the way");
                Err(Error::NotApplied)
            }
        }
    }

    fn apply(&self) -> Result<()> {
        let series = self.series()?;
        if series.is_empty() {
            println!("no patches to apply");
            return Ok(());
        }
        match self.state(&series)? {
            State::Applied => {
                println!("already applied");
                return Ok(());
            }
            State::Conflicting => {
                return fail(
                    "the series doesn't apply cleanly; see `git -C third_party/gpui status`",
                );
            }
            State::Unapplied => {}
        }
        self.require_pinned_head()?;
        self.require_clean("apply")?;
        let mut args = vec!["apply".to_owned()];
        args.extend(series.iter().map(|patch| patch.display().to_string()));
        Self::git(&self.layout.gpui, &args)?;
        println!("applied {} patches", series.len());
        Ok(())
    }

    fn unapply(&self) -> Result<()> {
        let series = self.series()?;
        let state = if series.is_empty() {
            State::Unapplied
        } else {
            self.state(&series)?
        };
        if state == State::Unapplied {
            println!("not applied");
            return Ok(());
        }
        self.require_pinned_head()?;
        if state != State::Applied {
            return fail(
                "the series doesn't reverse cleanly; see `git -C third_party/gpui status`",
            );
        }
        let mut args = vec!["apply".to_owned(), "--reverse".to_owned()];
        args.extend(series.iter().rev().map(|patch| patch.display().to_string()));
        Self::git(&self.layout.gpui, &args)?;
        println!("unapplied {} patches", series.len());
        Ok(())
    }

    fn edit(&self) -> Result<()> {
        if Self::git_succeeds(
            &self.layout.gpui,
            &["rev-parse", "--verify", "--quiet", EDIT_BRANCH],
        ) {
            return fail(format!(
                "branch {EDIT_BRANCH} already exists: finish with `cargo xtask gpui export`"
            ));
        }
        self.require_pinned_head()?;
        let series = self.series()?;
        if !series.is_empty() && self.state(&series)? == State::Applied {
            self.unapply()?;
        }
        self.require_clean("edit")?;
        self.copy_identity()?;
        Self::git(
            &self.layout.gpui,
            &["switch", "--quiet", "--create", EDIT_BRANCH],
        )?;
        if !series.is_empty() {
            let mut args = vec!["am".to_owned(), "--quiet".to_owned(), "--3way".to_owned()];
            args.extend(series.iter().map(|patch| patch.display().to_string()));
            Self::git(&self.layout.gpui, &args)?;
        }
        println!(
            "editing on branch {EDIT_BRANCH} in third_party/gpui: one upstreamable change per \
             commit, then `cargo xtask gpui export`"
        );
        Ok(())
    }

    fn export(&self) -> Result<()> {
        if self.branch()?.as_deref() != Some(EDIT_BRANCH) {
            return fail(format!(
                "third_party/gpui isn't on branch {EDIT_BRANCH}; start with `cargo xtask gpui edit`"
            ));
        }
        self.require_clean("export")?;
        let pinned = self.pinned()?;

        let staging = self.layout.patches.join(".export");
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        fs::create_dir_all(&staging)?;
        let range = format!("{pinned}..HEAD");
        let output = staging.display().to_string();
        Self::git(
            &self.layout.gpui,
            &[
                "format-patch",
                "--quiet",
                "--zero-commit",
                "--no-signature",
                "--output-directory",
                &output,
                &range,
            ],
        )?;
        let mut exported: Vec<String> = fs::read_dir(&staging)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<_>>()?;
        exported.sort();

        for old in self.series()? {
            if old.exists() {
                fs::remove_file(old)?;
            }
        }
        for name in &exported {
            fs::rename(staging.join(name), self.layout.patches.join(name))?;
        }
        fs::remove_dir(&staging)?;
        let mut series = SERIES_HEADER.to_owned();
        for name in &exported {
            series.push_str(name);
            series.push('\n');
        }
        fs::write(self.layout.series_file(), series)?;

        // The commits now live in the patch files.
        Self::git(
            &self.layout.gpui,
            &["switch", "--quiet", "--detach", &pinned],
        )?;
        Self::git(
            &self.layout.gpui,
            &["branch", "--quiet", "--delete", "--force", EDIT_BRANCH],
        )?;
        println!("exported {} patches", exported.len());
        self.apply()
    }

    /// The patch files listed in `series`, in order.
    fn series(&self) -> Result<Vec<PathBuf>> {
        Ok(self.layout.series()?)
    }

    fn state(&self, series: &[PathBuf]) -> Result<State> {
        let scratch = std::env::temp_dir().join(format!(
            "kryptonrs-gpui-series-{}.index",
            std::process::id()
        ));
        Ok(self.layout.state(series, &scratch)?)
    }

    /// The commit the superproject pins the submodule to.
    fn pinned(&self) -> Result<String> {
        Ok(self.layout.pinned()?)
    }

    fn head(&self) -> Result<String> {
        Self::git(&self.layout.gpui, &["rev-parse", "HEAD"])
    }

    fn branch(&self) -> Result<Option<String>> {
        Ok(self.layout.branch()?)
    }

    fn require_pinned_head(&self) -> Result<()> {
        let (head, pinned) = (self.head()?, self.pinned()?);
        if head == pinned {
            return Ok(());
        }
        match self.branch()? {
            Some(branch) if branch == EDIT_BRANCH => {
                fail("an edit is in progress: finish with `cargo xtask gpui export`")
            }
            _ => fail(format!(
                "third_party/gpui is at {head}, not the pinned {pinned}; \
                 run `git submodule update third_party/gpui`"
            )),
        }
    }

    fn require_clean(&self, action: &str) -> Result<()> {
        let status = Self::git(&self.layout.gpui, &["status", "--porcelain"])?;
        if status.is_empty() {
            Ok(())
        } else {
            fail(format!(
                "can't {action}: third_party/gpui has changes outside the series:\n{status}"
            ))
        }
    }

    /// Commits made while editing carry this repository's identity, so the
    /// exported patches name the same author as its own commits.
    fn copy_identity(&self) -> Result<()> {
        for key in ["user.name", "user.email"] {
            if let Ok(value) = Self::git(&self.layout.root, &["config", "--local", "--get", key]) {
                Self::git(&self.layout.gpui, &["config", "--local", key, &value])?;
            }
        }
        Ok(())
    }

    /// Runs git and returns its trimmed standard output.
    fn git(dir: &Path, args: &[impl AsRef<std::ffi::OsStr>]) -> Result<String> {
        let output = Command::new("git").arg("-C").arg(dir).args(args).output()?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            fail(format!(
                "git {} failed:\n{}",
                args.first().map_or_else(String::new, |arg| arg
                    .as_ref()
                    .to_string_lossy()
                    .into_owned()),
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }

    fn git_succeeds(dir: &Path, args: &[impl AsRef<std::ffi::OsStr>]) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

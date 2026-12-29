//! Platform-injected [`LibraryCalendar`] global for Library views.
//!
//! Keeps `kr_shell` platform-free while letting the host binary (`kr_preview`
//! or the embedded browser shell) supply the OS calendar implementation once
//! at startup.

use std::sync::Arc;

use gpui::{App, Global};
use kr_core::presentation::library::dates::LibraryCalendar;

struct ShellLibraryCalendar(Arc<dyn LibraryCalendar + Send + Sync>);

impl Global for ShellLibraryCalendar {}

/// Installs the platform [`LibraryCalendar`] used when Library views compute
/// local date ranges and day headings.
pub fn init_library_calendar(calendar: Arc<dyn LibraryCalendar + Send + Sync>, cx: &mut App) {
    cx.set_global(ShellLibraryCalendar(calendar));
}

/// Lets the calendar load what its texts need while the Library opens.
pub(crate) fn prepare_library_calendar(cx: &App) {
    if let Some(ShellLibraryCalendar(calendar)) = cx.try_global() {
        let calendar = Arc::clone(calendar);
        cx.background_executor()
            .spawn(async move { calendar.prepare() })
            .detach();
    }
}

/// Returns the installed platform [`LibraryCalendar`], if initialized.
#[must_use]
pub fn library_calendar(cx: &App) -> Option<&(dyn LibraryCalendar + Send + Sync)> {
    cx.try_global::<ShellLibraryCalendar>()
        .map(|entry| entry.0.as_ref())
}

//! Krypton's browser UI, drawn with GPUI.
//!
//! Behaviour and state live in `kr_core`, the theme and generic elements in
//! `kr_ui`, and text in `kr_i18n`'s Fluent files. This crate draws app state
//! and turns input into requests to the browser, staying free of window
//! creation and platform crates so `kr_preview` and `kr_embed` mount the same
//! [`ChromeRoot`] views.

mod address;
mod appearance_sync;
mod browser;
mod browser_tools;
mod calendar;
mod chrome;
mod chrome_root;
mod command_bar;
mod downloads;
mod header;
mod host;
mod media;
mod menu;
mod notification;
mod permission_prompt;
mod session;
mod settings;
mod sidebar;
mod tab_preview;
mod tab_switcher;
mod toolbar;
mod workspace;

pub use browser::{Browser, MultiPageCapabilities, MultiPageCommand};
pub use calendar::{init_library_calendar, library_calendar};
pub use chrome::popup_backdrop::{
    PopupBackdropHandle, PopupBackdropInstaller, PopupBackdropRectPx, PopupBackdropSpec,
    init_popup_backdrop,
};
pub use chrome_root::{ChromeRoot, ChromeRootEvent, mount_chrome};
pub use host::{
    ChromeSurface, EdgeHoverState, NoopShellHost, PopupAnchorCallback, ShellHost, TextInputSurface,
    ToolWindowKind,
};
pub use session::{
    DirtySignal, ShellSession, create_session, drag_threshold_px, init_drag_threshold,
};
pub use settings::{SettingsView, mount_settings};

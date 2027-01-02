//! Krypton's browser UI, drawn with GPUI.
//!
//! Behaviour and state live in `kr_core`, the theme and generic elements in
//! `kr_ui`, and text in `kr_i18n`'s Fluent files. This crate draws app state
//! and turns input into requests to the browser, staying free of window
//! creation and platform crates so `kr_preview` and `kr_embed` mount the same
//! [`ChromeRoot`] views.

mod address;
mod appearance_sync;
mod assistant;
mod browser;
mod browser_dialog;
mod browser_tools;
mod byte_size;
mod calendar;
mod chat_panel;
mod chrome;
mod chrome_root;
mod command_bar;
mod downloads;
mod find_bar;
mod header;
mod host;
mod inbox;
mod library;
mod media;
mod menu;
mod multi_page;
mod notification;
mod onboarding;
mod permission_prompt;
mod plugins;
mod program_bar;
mod quick_window;
mod session;
mod settings;
mod sidebar;
mod sync;
mod tab_preview;
mod tab_switcher;
mod toolbar;
mod workspace;

pub use appearance_sync::theme_look;
pub use assistant::{AssistantBrowser, ChatLook, ChatPlacement};
pub use browser::{Browser, MultiPageCapabilities, MultiPageCommand};
pub use calendar::{init_library_calendar, library_calendar};
pub use chrome::popup_backdrop::{
    PopupBackdropHandle, PopupBackdropInstaller, PopupBackdropRectPx, PopupBackdropSpec,
    init_popup_backdrop,
};
pub use chrome::reveal_material::{
    RevealMaterialHandle, RevealMaterialInstaller, RevealMaterialSpec, init_reveal_material,
};
pub use chrome::window_corners::browser_window_radius;
pub use chrome_root::{ChromeRoot, ChromeRootEvent, mount_chrome};
pub use host::{
    ChatPart, ChromeSurface, EdgeHoverState, FlyoutLightDismiss, NoopShellHost,
    PopupAnchorCallback, ShellHost, TextInputSurface, ToolWindowKind,
};
pub use plugins::{Draft, DraftAsset, DraftDecision, DraftResult, InstalledDraft};
pub use session::{
    DirtySignal, ShellSession, WindowButtonPointer, create_session, create_session_with_theme,
    drag_threshold_px, init_drag_threshold,
};
pub use settings::{SettingsView, mount_settings};

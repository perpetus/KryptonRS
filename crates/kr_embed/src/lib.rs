//! Host attachment and ABI entry points for embedded chrome.

#![cfg(all(
    any(windows, target_os = "linux", target_os = "macos"),
    target_pointer_width = "64",
    feature = "embed-shell"
))]
#![cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "native backends do not yet deliver hosted input or window events"
    )
)]

mod abi_input;
mod address_abi;
mod agent_abi;
mod agent_programs_abi;
mod allocator;
mod boost_abi;
mod browser_abi;
mod browser_tools_abi;
mod catalog_abi;
mod chat_panel_abi;
mod containers_abi;
mod dialogs_abi;
mod dictation_abi;
mod downloads_abi;
mod find_abi;
mod folder_abi;
#[cfg(windows)]
mod glass_abi;
mod host;
mod host_channel;
mod import_abi;
mod inbox_abi;
mod library_abi;
mod logging;
mod look_abi;
mod media_abi;
mod menu_abi;
mod menu_metadata_abi;
mod multi_page_abi;
mod native_focus;
mod navigation_abi;
mod notification_abi;
mod onboarding_abi;
mod plugins_abi;
mod privacy_abi;
mod problems;
mod quick_window_abi;
mod reentrancy;
mod registry;
mod reveal;
mod search_engines_abi;
mod session_browser;
mod settings_abi;
mod snapshot;
mod stats;
mod surfaces;
mod sync_abi;
mod sync_account_abi;
mod tab_abi;
mod url_drop_target;
mod window_abi;
mod window_backdrop;
mod window_buttons;
mod workspace_abi;

mod input;
mod platform;
mod shell;

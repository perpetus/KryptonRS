//! Host attachment and ABI entry points for embedded chrome.

#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod abi_input;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod address_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod boost_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod browser_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod browser_tools_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod catalog_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod containers_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod dictation_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod downloads_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod folder_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod host;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod hosted_window;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod import_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod inbox_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod library_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod logging;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod media_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod menu_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod menu_metadata_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod multi_page_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod native_focus;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod native_input;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod native_titlebar;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod navigation_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod notification_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod onboarding_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod popup_backdrop;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod privacy_abi;
#[cfg(feature = "embed-shell")]
mod quick_window_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod reentrancy;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod registry;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod reveal;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod runtime;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod search_engines_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod session_browser;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod settings_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod settings_window;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod snapshot;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod stats;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod surfaces;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod tab_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod tool_window;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod url_drop_target;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod window_abi;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod window_backdrop;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod window_buttons;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-shell"))]
mod window_move;
#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod workspace_abi;

#[cfg(all(windows, target_pointer_width = "64", feature = "embed-spike"))]
mod spike;

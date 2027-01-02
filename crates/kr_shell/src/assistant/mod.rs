//! The assistant: what the interface asks the browser for, and its page.

mod browser;
pub(crate) mod chat_tools;
pub(crate) mod mark;
pub(crate) mod menu_parts;
pub(crate) mod model_picker;
pub(crate) mod page_controls;
pub(crate) mod page_under;
pub(crate) mod permission_text;
pub(crate) mod provider_tile;
pub(crate) mod setup_text;
mod start_page;
pub(crate) mod tab_picker;

pub use browser::{AssistantBrowser, ChatLook, ChatPlacement};
pub(crate) use start_page::StartPageView;

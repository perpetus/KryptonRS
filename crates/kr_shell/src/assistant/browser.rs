//! What the interface asks the browser's assistant for.

use gpui::App;
use kr_core::{
    core::{color::Color, geometry::Rect},
    model::agent::AgentCommand,
};

/// The colours around the answers, which the browser draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLook {
    pub dark: bool,
    pub background: Color,
    pub border: Color,
    pub text: Color,
    pub accent: Color,
    /// Readable on `accent`.
    pub accent_text: Color,
}

/// Where the window shows its chat, in window client DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChatPlacement {
    /// The whole chat. Empty while the window shows none.
    pub chat: Rect,
    /// Where the answers go. Empty while there are none.
    pub transcript: Rect,
    /// Of the chat's corners.
    pub radius: f32,
    /// The chat fills a new tab page instead of standing beside a page.
    pub full_page: bool,
    pub look: ChatLook,
}

/// The assistant's part of [`crate::Browser`]. A browser without one keeps the
/// defaults, and the interface never offers it.
pub trait AssistantBrowser: 'static {
    fn assistant_command(&self, _command: AgentCommand, _cx: &mut App) {}

    /// Follows the chat's place and colours.
    fn place_chat(&self, _placement: ChatPlacement, _cx: &mut App) {}
}

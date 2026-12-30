//! Layout sizes that differ by look, in DIPs.
//!
//! Only sizes with more than one value are here. The others stay constants in
//! their own area of [`crate::metrics`].

mod gnome;
mod macos;
mod plasma;
mod windows;

pub use gnome::GNOME;
pub use macos::MACOS;
pub use plasma::PLASMA;
pub use windows::WINDOWS;

/// Sizes that the layout of the window's chrome depends on.
#[derive(Debug)]
pub struct ChromeMetrics {
    /// Whether a toolbar in the title bar's row takes that row's height, as
    /// it does when the system draws the window buttons into it.
    pub follows_title_bar: bool,
    /// A row in the sidebar.
    pub tab_height: f32,
    /// A tab in a horizontal strip, and the space above and below it.
    pub strip_tab_height: f32,
    pub strip_tab_gap: f32,
    pub toolbar_height: f32,
    /// The toolbar that Compact mode reveals.
    pub compact_toolbar_height: f32,
    pub header_height: f32,
    /// The header when the sidebar holds the only toolbar.
    pub single_header_height: f32,
    pub button_size: f32,
    pub button_margin: f32,
    /// The width of each window button's cell in a row that the interface draws.
    /// Window buttons follow the desktop, not the chosen look.
    pub caption_button_width: f32,
    /// The room between the cells and their side of the bar.
    pub caption_edge: f32,
    /// Whether the window buttons are on the left.
    pub captions_leading: bool,
    pub sidebar_padding: f32,
    pub sidebar_default_width: f32,
    pub sidebar_min_width: f32,
    /// Page corners for the standard, compact and minimal margins.
    pub card_radius: f32,
    pub compact_page_radius: f32,
    pub minimal_page_radius: f32,
}

impl ChromeMetrics {
    /// A toolbar button with the space around it.
    #[must_use]
    pub const fn button_extent(&self) -> f32 {
        self.button_size + 2.0 * self.button_margin
    }

    /// The height of the row shared with a system title bar of `native` height.
    #[must_use]
    pub const fn title_row_height(&self, native: f32) -> f32 {
        if self.follows_title_bar {
            native
        } else {
            native.max(self.toolbar_height)
        }
    }

    /// The three window buttons.
    #[must_use]
    pub const fn caption_width(&self) -> f32 {
        3.0 * self.caption_button_width
    }

    /// The window buttons with the room on both sides of them.
    #[must_use]
    pub const fn caption_inset(&self) -> f32 {
        self.caption_width() + 2.0 * self.caption_edge
    }
}

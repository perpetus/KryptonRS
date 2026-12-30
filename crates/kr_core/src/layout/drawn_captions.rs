//! Window buttons that the interface draws: which ones, on which side and in
//! which bar.

use crate::{
    core::geometry::Rect,
    model::{
        look::ResolvedLook,
        window::{CaptionSource, NativeTitleBarMetrics, WindowCommand},
    },
};

/// The bar that holds the window buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptionHome {
    /// The system draws them, or nothing shows them now.
    #[default]
    None,
    Toolbar,
    /// The top of a docked sidebar that holds the only toolbar.
    Sidebar,
    /// The strip that slides over the page's top edge.
    Strip,
}

/// The window buttons from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionSet {
    /// On the window's left side.
    pub leading: bool,
    pub buttons: [WindowCommand; 3],
}

impl CaptionSet {
    /// All three, with close next to the window's side.
    #[must_use]
    pub const fn new(leading: bool) -> Self {
        let buttons = if leading {
            [
                WindowCommand::Close,
                WindowCommand::Minimize,
                WindowCommand::ToggleMaximize,
            ]
        } else {
            [
                WindowCommand::Minimize,
                WindowCommand::ToggleMaximize,
                WindowCommand::Close,
            ]
        };
        Self { leading, buttons }
    }
}

impl Default for CaptionSet {
    fn default() -> Self {
        Self::new(false)
    }
}

/// The window buttons as placed, in client DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawnCaptions {
    pub home: CaptionHome,
    /// The buttons' cells side by side, as high as their bar.
    pub bounds: Rect,
    pub set: CaptionSet,
}

impl DrawnCaptions {
    /// Puts the buttons at their side of `bar`.
    #[must_use]
    pub fn in_bar(home: CaptionHome, bar: Rect, system: ResolvedLook) -> Self {
        let metrics = system.metrics();
        let set = CaptionSet::new(metrics.captions_leading);
        let width = metrics.caption_width();
        let x = if set.leading {
            bar.x + metrics.caption_edge
        } else {
            bar.right() - metrics.caption_edge - width
        };
        Self {
            home,
            bounds: Rect { x, width, ..bar },
            set,
        }
    }

    #[must_use]
    pub const fn shown(&self) -> bool {
        !matches!(self.home, CaptionHome::None)
    }

    /// Minimize, maximize and close, wherever the system puts each.
    #[must_use]
    pub fn cells(&self) -> [Rect; 3] {
        let mut cells = [Rect::default(); 3];
        if self.shown() {
            let width = self.bounds.width / 3.0;
            let mut x = self.bounds.x;
            for button in self.set.buttons {
                let cell = Rect {
                    x,
                    width,
                    ..self.bounds
                };
                let [minimize, maximize, close] = &mut cells;
                *match button {
                    WindowCommand::Minimize => minimize,
                    WindowCommand::ToggleMaximize => maximize,
                    WindowCommand::Close => close,
                } = cell;
                x += width;
            }
        }
        cells
    }
}

/// The title bar in this look. Its source is [`CaptionSource::Interface`]
/// exactly when the interface draws the window buttons. Every look keeps the
/// buttons of the `system` it runs on, on the side they have there.
#[must_use]
pub fn resolve_title_bar(
    titlebar: NativeTitleBarMetrics,
    look: ResolvedLook,
    system: ResolvedLook,
) -> NativeTitleBarMetrics {
    let drawn = match titlebar.source {
        CaptionSource::System => false,
        CaptionSource::ByLook => system != ResolvedLook::Windows,
        CaptionSource::Interface => true,
    };
    if !titlebar.enabled || !drawn {
        return NativeTitleBarMetrics {
            source: CaptionSource::System,
            ..titlebar
        };
    }
    let metrics = system.metrics();
    let inset = metrics.caption_inset();
    let (left_inset, right_inset) = if metrics.captions_leading {
        (inset, 0.0)
    } else {
        (0.0, inset)
    };
    NativeTitleBarMetrics {
        enabled: true,
        source: CaptionSource::Interface,
        height: look.metrics().toolbar_height,
        left_inset,
        right_inset,
    }
}

/// `bar` without the room its window buttons take.
#[must_use]
pub fn beside_captions(bar: Rect, titlebar: NativeTitleBarMetrics) -> Rect {
    let left = titlebar.left_inset.clamp(0.0, bar.width.max(0.0));
    let right = titlebar.right_inset.clamp(0.0, (bar.width - left).max(0.0));
    Rect {
        x: bar.x + left,
        width: (bar.width - left - right).max(0.0),
        ..bar
    }
}

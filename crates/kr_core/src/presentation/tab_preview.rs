//! Tab preview placement, appearance and display-only URL handling.

use std::time::Duration;

use crate::core::{
    color::{Color, mix},
    flags::Flags,
    geometry::Rect,
    ids::{ImageId, TabId},
};
use crate::layout::{popup_layout::popup_viewport, shell_layout::ShellLayout};
use crate::metrics::tab_preview as metrics;
use crate::model::{
    address::display_url_authority,
    appearance::AppearanceFlag,
    layout::TabLayout,
    tabs::{TabFlag, TabPreviewFlag},
    ui_text::tab_preview::TabPreviewText,
};
use crate::state::{tab_previews::TabPreviewState, tabs::TabsState};

/// The memory amount and unit to display, preserving exact byte counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreviewMemoryAmount {
    Unavailable,
    Bytes(u64),
    Scaled { amount: f64, unit: TabPreviewText },
}

impl PreviewMemoryAmount {
    /// Select a decimal unit. The view displays scaled amounts to one decimal place.
    fn from_bytes(bytes: u64) -> Self {
        if bytes < 1000 {
            return Self::Bytes(bytes);
        }
        let mut amount = bytes as f64;
        for unit in [
            TabPreviewText::Kilobytes,
            TabPreviewText::Megabytes,
            TabPreviewText::Gigabytes,
            TabPreviewText::Terabytes,
            TabPreviewText::Petabytes,
        ] {
            amount /= 1000.0;
            if amount < 1000.0 {
                return Self::Scaled { amount, unit };
            }
        }
        Self::Scaled {
            amount: amount / 1000.0,
            unit: TabPreviewText::Exabytes,
        }
    }
}

/// The source of the visible memory line independently of the measured amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewMemoryLine<'a> {
    Hidden,
    Provided(&'a str),
    Localized,
}

/// Browser-supplied status or the ordered, translatable status fragments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewStatus<'a> {
    Provided(&'a str),
    Localized([Option<TabPreviewText>; 7]),
}

/// Borrowed data and translated message keys for the current tab preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabPreview<'a> {
    pub tab: TabId,
    pub request_id: u32,
    pub title: &'a str,
    pub domain: &'a str,
    pub favicon: Option<ImageId>,
    pub thumbnail: Option<ImageId>,
    pub show_image: bool,
    pub memory_label: TabPreviewText,
    pub memory_amount: PreviewMemoryAmount,
    pub memory_line: PreviewMemoryLine<'a>,
    pub status: PreviewStatus<'a>,
}

/// Apply per-preview overrides, display preferences, and tab status ordering.
#[must_use]
pub fn present_tab_preview<'a>(
    preview: &'a TabPreviewState,
    tabs: &'a TabsState,
    appearance: Flags<AppearanceFlag>,
) -> Option<TabPreview<'a>> {
    use TabPreviewText as Text;

    let tab = tabs.find(preview.tab?)?;
    let data = &preview.data;
    let flags = data.flags;
    let provided = flags.has(TabPreviewFlag::LabelsProvided);
    let show_image =
        !appearance.has(AppearanceFlag::HideHoverImages) && !flags.has(TabPreviewFlag::NoImage);
    let (title, domain) = if provided {
        (data.title.as_str(), data.domain.as_str())
    } else {
        (&*tab.title, tab_preview_domain(&tab.url))
    };
    let memory_label = if flags.has(TabPreviewFlag::MemoryEstimated) {
        Text::MemoryEstimated
    } else {
        Text::MemoryUsage
    };
    let memory_amount = if flags.has(TabPreviewFlag::MemoryKnown) {
        PreviewMemoryAmount::from_bytes(data.memory_usage_bytes)
    } else {
        PreviewMemoryAmount::Unavailable
    };
    let memory_line = if appearance.has(AppearanceFlag::HideHoverMemory) {
        PreviewMemoryLine::Hidden
    } else if provided {
        PreviewMemoryLine::Provided(&data.memory_text)
    } else {
        PreviewMemoryLine::Localized
    };
    let status = if provided {
        PreviewStatus::Provided(&data.status)
    } else {
        let audio = if tab.flags.has(TabFlag::Muted) {
            Some(Text::AudioMuted)
        } else {
            tab.flags
                .has(TabFlag::Audible)
                .then_some(Text::PlayingAudio)
        };
        PreviewStatus::Localized([
            flags
                .has(TabPreviewFlag::Sample)
                .then_some(Text::PreviewSample),
            flags
                .has(TabPreviewFlag::Sleeping)
                .then_some(Text::Sleeping),
            tab.flags.has(TabFlag::Crashed).then_some(Text::TabCrashed),
            tab.flags.has(TabFlag::Loading).then_some(Text::TabLoading),
            audio,
            tab.flags.has(TabFlag::Recording).then_some(Text::Recording),
            tab.flags.has(TabFlag::Capturing).then_some(Text::Capturing),
        ])
    };
    Some(TabPreview {
        tab: tab.id,
        request_id: preview.request,
        title,
        domain,
        favicon: tab.favicon,
        thumbnail: data.thumbnail.filter(|_| show_image),
        show_image,
        memory_label,
        memory_amount,
        memory_line,
        status,
    })
}

/// Colors supplied by the current theme for the tab preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabPreviewTheme {
    pub dark: bool,
    pub high_contrast: bool,
    pub gradient_start: Color,
    pub gradient_base: Color,
    pub overlay: Color,
    pub overlay_border: Color,
    pub page_background: Color,
}

/// Resolved colors for the tab preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabPreviewColors {
    pub background: Color,
    pub border: Color,
    pub thumbnail: Color,
}

/// Tint the card with the current workspace gradient and preserve its alpha.
#[must_use]
pub const fn resolve_tab_preview_colors(theme: TabPreviewTheme) -> TabPreviewColors {
    let (background, border, thumbnail) = if theme.dark {
        (
            metrics::DARK_BACKGROUND,
            metrics::DARK_BORDER,
            metrics::DARK_THUMBNAIL,
        )
    } else {
        (theme.overlay, theme.overlay_border, theme.page_background)
    };
    let background = if theme.high_contrast {
        theme.gradient_base
    } else {
        mix(background, theme.gradient_start, metrics::THEME_TINT).with_alpha(background.a())
    };
    TabPreviewColors {
        background,
        border,
        thumbnail,
    }
}

/// The page-facing side of a tab's preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPreviewPlacement {
    Left,
    Right,
    Below,
}

/// Horizontal strips show previews below the chrome. Sidebars show them beside it.
#[must_use]
pub const fn tab_preview_placement_for(layout: &ShellLayout) -> TabPreviewPlacement {
    if !matches!(layout.tabs, TabLayout::Vertical) {
        TabPreviewPlacement::Below
    } else if layout.sidebar_on_right {
        TabPreviewPlacement::Left
    } else {
        TabPreviewPlacement::Right
    }
}

/// Rest the pointer longer over wide tabs where the title is already easier to read.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The source rounds the delay to whole milliseconds"
)]
pub fn tab_preview_show_delay(width: f32, minimum: f32, standard: f32) -> Duration {
    let mut delay = metrics::SHOW_DELAY_MINIMUM_MS;
    if width > minimum && standard > minimum {
        let fraction = (width - minimum + 1.0).ln() / (standard - minimum + 1.0).ln();
        delay += fraction * (metrics::SHOW_DELAY_MAXIMUM_MS - metrics::SHOW_DELAY_MINIMUM_MS);
        if width >= standard {
            delay += metrics::SHOW_DELAY_STANDARD_EXTRA_MS;
        }
    }
    Duration::from_millis(delay.round() as u64)
}

/// Available client area under the horizontal chrome.
#[must_use]
pub fn horizontal_tab_preview_viewport(client: Rect, chrome: Rect) -> Rect {
    let viewport = popup_viewport(client);
    if viewport.is_empty() || chrome.is_empty() {
        return Rect::default();
    }
    let y = (chrome.bottom() + metrics::PLACEMENT_GAP).clamp(viewport.y, viewport.bottom());
    Rect {
        y,
        height: viewport.bottom() - y,
        ..viewport
    }
}

/// Place a preview below the horizontal chrome and align it to the tab's inline start.
#[must_use]
pub fn place_horizontal_tab_preview(
    client: Rect,
    chrome: Rect,
    tab: Rect,
    desired_height: f32,
    right_to_left: bool,
) -> Rect {
    if client.is_empty() || chrome.is_empty() || tab.is_empty() {
        return Rect::default();
    }
    let viewport = horizontal_tab_preview_viewport(client, chrome);
    if viewport.is_empty() || !desired_height.is_finite() {
        return Rect::default();
    }
    let width = measure_tab_preview(viewport.width).width;
    let left = if right_to_left {
        tab.right() - width
    } else {
        tab.x
    };
    Rect {
        x: left.clamp(viewport.x, (viewport.right() - width).max(viewport.x)),
        y: viewport.y,
        width,
        height: desired_height.clamp(0.0, viewport.height),
    }
}

/// Display only the authority of a hierarchical URL after discarding credentials.
/// Opaque URLs retain the original text.
#[must_use]
pub fn tab_preview_domain(url: &str) -> &str {
    display_url_authority(url)
}

/// Layout dimensions of the preview card's full-width thumbnail.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabPreviewMetrics {
    pub width: f32,
    pub thumbnail_height: f32,
}

/// Preserve the thumbnail aspect ratio when the card must narrow.
#[must_use]
pub const fn measure_tab_preview(available_width: f32) -> TabPreviewMetrics {
    let width = if available_width.is_nan() {
        0.0
    } else {
        available_width.min(metrics::WIDTH).max(0.0)
    };
    let image_width = (width - 2.0 * metrics::BORDER_WIDTH).max(0.0);
    TabPreviewMetrics {
        width,
        thumbnail_height: image_width / metrics::THUMBNAIL_ASPECT_RATIO,
    }
}

/// Measure the preview using the page-side room available for the active layout.
#[must_use]
pub fn measure_tab_preview_for_layout(client: Rect, layout: &ShellLayout) -> TabPreviewMetrics {
    if layout.tabs != TabLayout::Vertical {
        return measure_tab_preview(horizontal_tab_preview_viewport(client, layout.toolbar).width);
    }
    let available = if layout.sidebar.is_empty() {
        0.0
    } else if layout.sidebar_on_right {
        layout.sidebar.x - metrics::PLACEMENT_GAP - client.x
    } else {
        client.right() - layout.sidebar.right() - metrics::PLACEMENT_GAP
    };
    measure_tab_preview(available)
}

/// Narrow the card to the page-side room beside the sidebar and clamp its vertical position.
#[must_use]
pub fn place_tab_preview(
    client: Rect,
    sidebar: Rect,
    tab: Rect,
    desired_height: f32,
    on_right: bool,
) -> Rect {
    if client.is_empty() || sidebar.is_empty() || tab.is_empty() {
        return Rect::default();
    }
    let edge = if on_right {
        sidebar.x - metrics::PLACEMENT_GAP
    } else {
        sidebar.right() + metrics::PLACEMENT_GAP
    };
    let available = if on_right {
        edge - client.x
    } else {
        client.right() - edge
    };
    let width = measure_tab_preview(available).width;
    let height = desired_height.clamp(0.0, client.height);
    Rect {
        x: if on_right { edge - width } else { edge },
        y: tab
            .y
            .clamp(client.y, (client.bottom() - height).max(client.y)),
        width,
        height,
    }
}

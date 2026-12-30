//! Horizontal tab sizing and placement of the navigation and tab rows.

use crate::core::{flags::Flags, geometry::Rect};
use crate::layout::{
    drawn_captions::{CaptionHome, DrawnCaptions, beside_captions, resolve_title_bar},
    shell_layout::{
        ShellLayout, ShellLayoutInput, client_bounds, compact_target, fullscreen,
        page_frame_margin, page_frame_radius, place_compact_surfaces,
    },
};
use crate::metrics::{compact, horizontal_tabs as horizontal, look::ChromeMetrics, tabs};
use crate::model::{
    layout::{LayoutFlag, LayoutPrefs, TabLayout, tab_layout_of},
    window::{CaptionSource, WindowState},
};

/// Active and inactive tab widths, excluding margins.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HorizontalTabWidths {
    pub active: f32,
    pub inactive: f32,
}

/// Share the available space up to the standard width. Keep the active tab at
/// its minimum first, then allow the strip to clip inactive tabs.
#[must_use]
pub fn horizontal_tab_widths_for(
    available: f32,
    count: usize,
    has_active: bool,
) -> HorizontalTabWidths {
    if count == 0 || !available.is_finite() || available <= 0.0 {
        return HorizontalTabWidths::default();
    }

    let margins = 2.0 * tabs::INSET;
    let active = horizontal::TAB_MINIMUM_ACTIVE_WIDTH;
    let shared = available / count as f32 - margins;
    if shared >= active {
        let width = shared.min(horizontal::TAB_STANDARD_WIDTH);
        return HorizontalTabWidths {
            active: width,
            inactive: width,
        };
    }

    let inactive_count = count - usize::from(has_active);
    if inactive_count == 0 {
        return HorizontalTabWidths {
            active,
            inactive: active,
        };
    }
    let rest = available - if has_active { active + margins } else { 0.0 };
    let inactive = (rest / inactive_count as f32 - margins)
        .clamp(horizontal::TAB_MINIMUM_INACTIVE_WIDTH, active);
    HorizontalTabWidths { active, inactive }
}

/// Full tab extent, including the margins of clipped tabs.
#[must_use]
pub const fn horizontal_tabs_extent(
    widths: HorizontalTabWidths,
    count: usize,
    has_active: bool,
) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let active = has_active as usize;
    let margins = 2.0 * tabs::INSET;
    active as f32 * (widths.active + margins)
        + (count - active) as f32 * (widths.inactive + margins)
}

/// Position the new-tab button next to the visible tab extent.
#[must_use]
pub const fn horizontal_new_tab_offset(
    viewport_width: f32,
    tabs_extent: f32,
    right_to_left: bool,
) -> f32 {
    if !viewport_width.is_finite() || !tabs_extent.is_finite() || viewport_width <= 0.0 {
        return 0.0;
    }
    let gap = viewport_width - tabs_extent.clamp(0.0, viewport_width);
    if right_to_left { gap } else { -gap }
}

/// Height available to a tab after the row's gaps.
#[must_use]
pub const fn horizontal_tab_height(row_height: f32, metrics: &ChromeMetrics) -> f32 {
    if !row_height.is_finite() || row_height <= 0.0 {
        return metrics.strip_tab_height;
    }
    (row_height - 2.0 * metrics.strip_tab_gap).clamp(0.0, metrics.strip_tab_height)
}

/// Controls visible in a tab row. An icon-only centered row sets both fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabRowContent {
    pub icon: bool,
    pub audio: bool,
    pub close: bool,
    pub centered: bool,
}

/// Whether a tab renders as a normal tab with a title rather than a compact
/// pinned tile (`Tab::ShouldRenderAsNormalTab`, `tab.cc:1470-1473`).
#[must_use]
pub const fn should_render_as_normal_tab(width: f32, pinned: bool) -> bool {
    !pinned
        || width
            >= horizontal::TAB_PINNED_WIDTH + horizontal::PINNED_EXTRA_WIDTH_TO_RENDER_AS_NORMAL
}

/// Extra spacing between the alert indicator and close button when both fit
/// inside a tab wide enough for inactive close buttons (`tab.cc:121, 581-585,
/// 1465-1467`).
#[must_use]
pub const fn extra_alert_close_padding(
    width: f32,
    showing_alert: bool,
    showing_close: bool,
) -> f32 {
    if showing_alert
        && showing_close
        && width - 2.0 * horizontal::TAB_CONTENT_INSET
            >= horizontal::TAB_CLOSE_MINIMUM_CONTENT_WIDTH
    {
        horizontal::ALERT_CLOSE_PADDING_ADJUSTMENT
    } else {
        0.0
    }
}

/// Host tab-strip visibility rules (`Tab::UpdateIconVisibility`,
/// `tab.cc:1293-1468`):
/// - Below [`horizontal::TAB_MINIMUM_INACTIVE_WIDTH`], hide all controls.
/// - Active tabs reserve the close button first, then alert, then site icon.
/// - Inactive tabs reserve alert, then site icon, then close only when contents
///   width is at least [`horizontal::TAB_CLOSE_MINIMUM_CONTENT_WIDTH`] (68 DIP).
/// - If an inactive tab fits no controls, show alert (if active) or site icon
///   centered and hide the title.
#[must_use]
pub const fn horizontal_tab_content(width: f32, active: bool, audio: bool) -> TabRowContent {
    if width.is_nan() || width < horizontal::TAB_MINIMUM_INACTIVE_WIDTH {
        return TabRowContent {
            icon: false,
            audio: false,
            close: false,
            centered: false,
        };
    }

    let contents_width = width - 2.0 * horizontal::TAB_CONTENT_INSET;
    let mut available = contents_width;
    let icon_extent = tabs::ICON_SIZE;
    let close_extent = tabs::CLOSE_BUTTON_SIZE;

    if active {
        let close = true;
        available -= close_extent;
        let show_audio = audio && available >= icon_extent;
        if show_audio {
            available -= icon_extent;
        }
        let show_icon = available >= icon_extent;
        return TabRowContent {
            icon: show_icon,
            audio: show_audio,
            close,
            centered: false,
        };
    }

    let mut show_audio = audio && available >= icon_extent;
    if show_audio {
        available -= icon_extent;
    }
    let mut show_icon = available >= icon_extent;
    if show_icon {
        available -= icon_extent;
    }
    let close =
        contents_width >= horizontal::TAB_CLOSE_MINIMUM_CONTENT_WIDTH && available >= close_extent;
    let centered = if !close && !show_audio && !show_icon {
        show_audio = audio;
        show_icon = !show_audio;
        show_audio || show_icon
    } else {
        false
    };
    TabRowContent {
        icon: show_icon,
        audio: show_audio,
        close,
        centered,
    }
}

/// Replace only the flags that select the tab layout.
#[must_use]
pub fn with_tab_layout(mut flags: Flags<LayoutFlag>, layout: TabLayout) -> Flags<LayoutFlag> {
    flags.set(LayoutFlag::TabsClassic, layout == TabLayout::Classic);
    flags.set(LayoutFlag::TabsCompact, layout == TabLayout::Compact);
    flags.set(LayoutFlag::TabsDynamic, layout == TabLayout::Dynamic);
    flags
}

/// Place horizontal chrome, including compact reveals and native caption reserves.
#[must_use]
pub fn compute_horizontal_layout(
    window: &WindowState,
    prefs: &LayoutPrefs,
    input: ShellLayoutInput,
) -> ShellLayout {
    let metrics = input.look.metrics();
    let titlebar = resolve_title_bar(input.native_titlebar, input.look, input.system_look);
    let drawn = titlebar.source == CaptionSource::Interface;
    let revealed = input.toolbar_revealed;
    let tabs = tab_layout_of(prefs.flags);
    let client = client_bounds(window);
    let mut result = ShellLayout {
        look: input.look,
        system_look: input.system_look,
        tabs,
        native_titlebar: titlebar,
        centered_address: prefs.flags.has(LayoutFlag::CenteredAddress)
            && tabs != TabLayout::Compact,
        card: client,
        ..ShellLayout::default()
    };
    if client.is_empty() || fullscreen(window) {
        return result;
    }

    let margin = page_frame_margin(client, prefs.flags);
    let reveal_width = compact::TOP_REVEAL_TRIGGER.min(client.height);
    // Buttons that the interface draws fit into any row.
    let caption = if titlebar.enabled && !drawn {
        titlebar.height.clamp(0.0, client.height)
    } else {
        0.0
    };
    let tab_height = if caption > 0.0 {
        metrics.title_row_height(caption)
    } else {
        metrics.strip_tab_height + 2.0 * metrics.strip_tab_gap
    };
    result.compact_mode = compact_target(prefs.flags, result.toolbar_layout);
    let hidden = result.horizontal_compact();
    let navigation = if hidden {
        metrics.compact_toolbar_height.min(client.height)
    } else if caption > 0.0 {
        metrics.title_row_height(caption).min(client.height)
    } else {
        let inline_tabs = if tabs == TabLayout::Compact {
            tab_height
        } else {
            0.0
        };
        metrics
            .toolbar_height
            .max(caption)
            .max(inline_tabs)
            .min(client.height)
    };
    result.chrome_row_height = navigation;
    let separate =
        tabs == TabLayout::Classic || (tabs == TabLayout::Dynamic && input.tab_count > 1);
    let strip = if separate {
        tab_height.min(client.height - navigation)
    } else {
        0.0
    };
    let height = navigation + strip;
    result.toolbar_visible = !hidden || revealed;
    result.toolbar_overlays = hidden && revealed;
    result.caption_overlay = hidden && titlebar.enabled;
    result.caption_visible = result.caption_overlay && revealed;
    result.toolbar = Rect {
        height: if result.toolbar_visible {
            height
        } else {
            reveal_width
        },
        ..client
    };
    place_compact_surfaces(&mut result, client, prefs.flags, input.show_shadows);
    result.navigation = Rect {
        y: result.toolbar.y
            + if tabs == TabLayout::Classic {
                strip
            } else {
                0.0
            },
        height: navigation,
        ..result.toolbar
    };
    result.tab_strip = if tabs == TabLayout::Compact {
        result.navigation
    } else {
        Rect {
            y: result.toolbar.y
                + if tabs == TabLayout::Dynamic {
                    navigation
                } else {
                    0.0
                },
            height: strip,
            ..result.toolbar
        }
    };

    // Caption buttons share only the top row. Applying their insets to both
    // rows would leave an empty band or shorten the lower tab strip.
    if drawn && result.toolbar_visible {
        let top = if result.tab_strip.is_empty() || result.navigation.y <= result.tab_strip.y {
            result.navigation
        } else {
            result.tab_strip
        };
        result.captions = DrawnCaptions::in_bar(CaptionHome::Toolbar, top, input.system_look);
        for row in [&mut result.navigation, &mut result.tab_strip] {
            if !row.is_empty() && row.y <= top.y {
                *row = beside_captions(*row, titlebar);
            }
        }
    } else if titlebar.enabled {
        let left = titlebar.left_inset.clamp(0.0, client.width);
        let right = titlebar.right_inset.clamp(0.0, client.width - left);
        for row in [&mut result.navigation, &mut result.tab_strip] {
            if !row.is_empty() && row.y < client.y + caption {
                let start = row.x.max(client.x + left);
                let end = row.right().min(client.right() - right);
                row.x = start;
                row.width = (end - start).max(0.0);
            }
        }
    }
    result.tab_strip_visible = result.toolbar_visible && (separate || tabs == TabLayout::Compact);
    let reserved_top = if hidden {
        margin
    } else {
        client.height.min(caption.max(height) + margin)
    };
    result.card = client.inset_edges(margin, reserved_top, margin, margin);
    result.card_radius = page_frame_radius(prefs.flags, metrics);
    if result.toolbar_visible && !result.toolbar.is_empty() {
        result.push_drag_region(result.toolbar);
    }
    result
}

/// Narrow the address field using the matching width threshold and center it
/// in the toolbar if that position fits inside its allotted slot.
#[must_use]
pub fn centered_address_bounds(slot: Rect, toolbar_width: f32, minimum_width: f32) -> Rect {
    if !toolbar_width.is_finite() || slot.is_empty() {
        return slot;
    }
    let Some((_, fraction)) = horizontal::CENTERED_STEPS
        .iter()
        .find(|&&(minimum, _)| toolbar_width >= minimum)
    else {
        return slot;
    };
    let maximum = horizontal::CENTERED_MAX_WIDTH.min(slot.width);
    let width = (slot.width - toolbar_width * fraction).clamp(minimum_width.min(maximum), maximum);
    let ideal = (toolbar_width - width) / 2.0;
    let x = if ideal >= slot.x && ideal + width <= slot.right() {
        ideal
    } else {
        slot.x + (slot.width - width) / 2.0
    };
    Rect { x, width, ..slot }
}

/// Keep room for the minimum tab allocation and cap the preferred address width.
#[must_use]
pub const fn compact_address_width(available: f32, minimum_address: f32, minimum_tabs: f32) -> f32 {
    if !available.is_finite() || available <= 0.0 {
        return 0.0;
    }
    let minimum = minimum_address.clamp(0.0, available);
    (available - minimum_tabs.max(0.0)).clamp(
        minimum,
        minimum.max(available.min(horizontal::COMPACT_ADDRESS_WIDTH)),
    )
}

//! Vertical sidebar and toolbar placement.

use crate::core::geometry::Rect;
use crate::layout::{
    drawn_captions::{CaptionHome, DrawnCaptions, beside_captions, resolve_title_bar},
    shell_layout::{
        ShellLayout, ShellLayoutInput, clamp_sidebar_width, client_bounds, compact_target,
        frameless, fullscreen, page_frame_margin, page_frame_radius, place_compact_surfaces,
    },
};
use crate::metrics::{compact, look::ChromeMetrics, sidebar, tabs, window as frame};
use crate::model::{
    layout::{CompactMode, LayoutFlag, LayoutPrefs, ToolbarLayout, browser_layout_of},
    window::{CaptionSource, WindowState},
};

pub(super) fn compute_vertical_layout(
    layout: &mut ShellLayout,
    window: &WindowState,
    prefs: &LayoutPrefs,
    input: ShellLayoutInput,
) {
    let metrics = input.look.metrics();
    let titlebar = resolve_title_bar(input.native_titlebar, input.look, input.system_look);
    let drawn = titlebar.source == CaptionSource::Interface;
    let flags = prefs.flags;
    let client = client_bounds(window);
    layout.look = input.look;
    layout.system_look = input.system_look;
    layout.native_titlebar = titlebar;
    layout.sidebar_on_right = flags.has(LayoutFlag::SidebarRight);
    layout.toolbar_layout = browser_layout_of(flags);
    let single = layout.toolbar_layout == ToolbarLayout::Single;
    // Whether the window buttons are on the sidebar's side of the window.
    let captions_by_sidebar = if drawn {
        input.system_look.metrics().captions_leading != layout.sidebar_on_right
    } else {
        layout.sidebar_on_right
    };
    layout.caption_overlay = single && titlebar.enabled && !captions_by_sidebar;
    layout.centered_address = flags.has(LayoutFlag::CenteredAddress);
    layout.compact_mode = compact_target(flags, layout.toolbar_layout);
    layout.sidebar_icon_only = !input.sidebar_creating_space
        && (layout.toolbar_layout == ToolbarLayout::Collapsed
            || flags.has(LayoutFlag::SidebarIconOnly));

    if fullscreen(window) || client.is_empty() {
        layout.card = client;
        return;
    }

    let frameless = frameless(flags);
    layout.single_frameless = single && frameless;
    let margin = page_frame_margin(client, flags);
    let reveal_width = if margin > 0.0 {
        margin
    } else {
        sidebar::REVEAL_WIDTH
    };
    layout.narrow_sidebar_rail =
        layout.sidebar_icon_only && flags.has(LayoutFlag::NarrowSidebarRail);
    let requested = prefs
        .sidebar_width
        .filter(|&width| width > 0.0)
        .unwrap_or(metrics.sidebar_default_width);
    let expanded = clamp_sidebar_width(requested, flags, titlebar.enabled, metrics);
    let width = client.width.min(if layout.narrow_sidebar_rail {
        sidebar::NARROW_RAIL_WIDTH
    } else if layout.sidebar_icon_only {
        sidebar::COLLAPSED_WIDTH
    } else {
        expanded
    });
    layout.sidebar_width = width;
    layout.card_radius = page_frame_radius(flags, metrics);

    let compact_sidebar = matches!(
        layout.compact_mode,
        CompactMode::HideSidebar | CompactMode::HideBoth
    );
    let compact_toolbar = matches!(
        layout.compact_mode,
        CompactMode::HideToolbar | CompactMode::HideBoth
    );
    let sidebar_padding = if layout.sidebar_icon_only {
        sidebar::COLLAPSED_PADDING
    } else {
        metrics.sidebar_padding
    };
    let tab_inset = if layout.narrow_sidebar_rail {
        0.0
    } else {
        tabs::INSET
    };
    let docked_gap = (margin - sidebar_padding - tab_inset).max(0.0);
    let too_narrow = client.width < width + docked_gap + frame::MINIMUM_PAGE_WIDTH;
    let autohide = flags.has(LayoutFlag::SidebarAutohide);
    let fully_hidden = flags.has(LayoutFlag::SidebarCollapsed);
    layout.sidebar_creating_space = input.sidebar_creating_space;
    layout.sidebar_visibility_overridden = input.sidebar_visibility.is_some();
    let sidebar_reserved = input.sidebar_visibility.unwrap_or(!fully_hidden)
        && !too_narrow
        && !autohide
        && !compact_sidebar;
    if titlebar.enabled {
        layout.caption_overlay = if single {
            !captions_by_sidebar || frameless || layout.compact_mode != CompactMode::Off
        } else {
            compact_toolbar
        };
    }
    // A docked sidebar that holds the only toolbar holds the buttons as well.
    let captions_in_sidebar = drawn && single && !layout.caption_overlay && sidebar_reserved;
    let sidebar_revealable = input
        .sidebar_visibility
        .unwrap_or(!fully_hidden && (compact_sidebar || autohide || (too_narrow && single)));
    let native_height = if titlebar.enabled {
        titlebar.height.clamp(0.0, client.height)
    } else {
        0.0
    };
    let toolbar_height = if compact_toolbar {
        metrics.compact_toolbar_height
    } else if native_height > 0.0 {
        metrics.title_row_height(native_height)
    } else {
        metrics.toolbar_height
    }
    .min(client.height);
    layout.chrome_row_height = if single {
        metrics.single_header_height.min(client.height)
    } else if compact_toolbar || native_height > 0.0 {
        toolbar_height
    } else {
        metrics.header_height.min(client.height)
    };
    let has_toolbar = !single;
    if has_toolbar {
        layout.toolbar_visible = !compact_toolbar || input.toolbar_revealed;
        layout.toolbar_overlays = compact_toolbar && input.toolbar_revealed;
        layout.toolbar = Rect {
            height: if layout.toolbar_visible {
                toolbar_height
            } else {
                reveal_width.min(client.width).min(client.height)
            },
            ..client
        };
        // A floating bar spans the window and holds the buttons itself, like a
        // toolbar that joins the page. Next to the system's own buttons it
        // would look like two bars.
        layout.joined_captions = titlebar.enabled && !drawn && layout.toolbar_overlays;
        if titlebar.enabled && !drawn && !compact_toolbar {
            let left =
                (client.x + titlebar.left_inset).clamp(layout.toolbar.x, layout.toolbar.right());
            let right = (client.right() - titlebar.right_inset).clamp(left, layout.toolbar.right());
            layout.toolbar.x = left;
            layout.toolbar.width = right - left;
        }
    }

    // The input strips fit into the page margin. A reveal leaves the page in place.
    let reserved_caption = if layout.caption_overlay || compact_toolbar || captions_in_sidebar {
        0.0
    } else {
        native_height
    };
    let reserved_toolbar = if has_toolbar && !compact_toolbar {
        toolbar_height
    } else {
        0.0
    };
    let top = client
        .height
        .min(margin.max(reserved_caption.max(reserved_toolbar) + margin));
    let side = if sidebar_reserved {
        width + docked_gap
    } else {
        margin
    }
    .max(margin);
    let (left, right) = if layout.sidebar_on_right {
        (margin, side)
    } else {
        (side, margin)
    };
    layout.card = client.inset_edges(left, top, right, margin);

    if layout.caption_overlay {
        layout.caption_visible = input.toolbar_revealed;
        let edge = reveal_width.min(client.height);
        layout.caption_reveal = Rect {
            x: if frameless { client.x } else { layout.card.x },
            y: client.y,
            width: if frameless {
                client.width
            } else {
                layout.card.width
            },
            height: if input.toolbar_revealed {
                native_height.max(edge)
            } else {
                edge
            },
        };
    }

    let sidebar_at_edge = |sidebar_width: f32, top_offset: f32| Rect {
        x: if layout.sidebar_on_right {
            client.right() - sidebar_width
        } else {
            client.x
        },
        y: client.y + top_offset,
        width: sidebar_width,
        height: (client.height - top_offset).max(0.0),
    };
    if sidebar_reserved {
        layout.sidebar_tabs_outset = (sidebar_padding - margin).max(0.0);
        layout.sidebar_page_row_inset = tab_inset.min((margin - sidebar_padding).max(0.0));
        let caption_inset = if layout.sidebar_on_right {
            titlebar.right_inset
        } else {
            titlebar.left_inset
        };
        let shares_caption_edge = titlebar.enabled
            && (!layout.caption_overlay || layout.caption_visible)
            && caption_inset > 0.0;
        let caption_offset =
            if shares_caption_edge && !layout.single_frameless && !captions_in_sidebar {
                native_height
            } else {
                0.0
            };
        layout.sidebar = sidebar_at_edge(width, caption_offset);
        layout.sidebar_visible = true;
    } else if sidebar_revealable || input.sidebar_creating_space {
        layout.sidebar_visible = input.sidebar_creating_space
            || input.sidebar_visibility.unwrap_or(input.sidebar_revealed);
        layout.sidebar_overlays = layout.sidebar_visible;
        // A floating sidebar starts below the top bar and its input strip.
        // The frameless single sidebar can share the page's top edge.
        let caption_offset = if !layout.caption_overlay
            || ((frameless || captions_by_sidebar) && layout.caption_visible)
        {
            native_height
        } else {
            0.0
        };
        let top_offset = if layout.single_frameless {
            0.0
        } else {
            layout.toolbar.height.max(caption_offset)
        };
        let reveal = if layout.sidebar_visible {
            width
        } else {
            reveal_width.min(client.width).min(client.height)
        };
        layout.sidebar = sidebar_at_edge(reveal, top_offset);
    }

    if has_toolbar && layout.toolbar_visible && sidebar_reserved {
        let top = layout.sidebar.y.max(layout.toolbar.bottom());
        layout.sidebar.height = (layout.sidebar.bottom() - top).max(0.0);
        layout.sidebar.y = top;
    }
    place_compact_surfaces(layout, client, flags, input.show_shadows);
    let controls = if drawn && has_toolbar && layout.toolbar_visible {
        layout.captions =
            DrawnCaptions::in_bar(CaptionHome::Toolbar, layout.toolbar, input.system_look);
        layout.toolbar_controls = beside_captions(layout.toolbar, titlebar);
        layout.toolbar_controls
    } else {
        if layout.joined_captions {
            layout.toolbar_controls = layout.toolbar;
        }
        layout.toolbar
    };
    if has_toolbar && !layout.sidebar_on_right && (sidebar_reserved || layout.sidebar_icon_only) {
        let slot_end = if sidebar_reserved {
            layout.card.x
        } else {
            client.x + width
        };
        layout.toolbar_sidebar_slot_width = (slot_end - controls.x).max(0.0);
    } else if has_toolbar && layout.sidebar_on_right && !layout.sidebar_icon_only {
        layout.toolbar_sidebar_slot_width = (layout.card.x - controls.x).max(0.0);
    }

    // A docked sidebar keeps its top edge. A floating one gives that edge to the captions.
    if single
        && layout.sidebar_visible
        && !layout.sidebar_overlays
        && !layout.sidebar_hover.is_empty()
        && !layout.caption_reveal.is_empty()
    {
        if layout.sidebar_on_right {
            layout.caption_reveal.width = (layout.sidebar_hover.x - client.x).max(0.0);
        } else {
            let edge = layout.sidebar_hover.right();
            layout.caption_reveal.x = edge;
            layout.caption_reveal.width = (client.right() - edge).max(0.0);
        }
    }
    if single && layout.caption_visible {
        layout.caption_strip = Rect {
            height: compact::CAPTION_HEIGHT.min(client.height),
            ..layout.caption_reveal
        };
        layout.caption_reveal.height = layout
            .caption_reveal
            .height
            .max(layout.caption_strip.height);
        if drawn {
            layout.captions =
                DrawnCaptions::in_bar(CaptionHome::Strip, layout.caption_strip, input.system_look);
        }
    }
    if captions_in_sidebar {
        place_captions_in_sidebar(layout, metrics);
    }

    // Views hit-test blank toolbar and sidebar surfaces for window movement.
    let reserve_caption =
        titlebar.enabled && !drawn && (!layout.caption_overlay || layout.caption_visible);
    let (left_inset, right_inset) = if reserve_caption {
        (titlebar.left_inset, titlebar.right_inset)
    } else {
        (0.0, 0.0)
    };
    let drag_left = layout.card.x.max(client.x + left_inset);
    let drag_right = layout.card.right().min(client.right() - right_inset);
    let page_strip = if layout.caption_strip.is_empty() {
        Rect {
            x: drag_left,
            y: client.y + layout.toolbar.height,
            width: (drag_right - drag_left).max(0.0),
            height: (top - layout.toolbar.height).max(0.0),
        }
    } else {
        let x = drag_left.max(layout.caption_strip.x);
        Rect {
            x,
            y: client.y,
            width: (drag_right.min(layout.caption_strip.right()) - x).max(0.0),
            height: layout.caption_strip.height,
        }
    };
    if !page_strip.is_empty() {
        layout.push_drag_region(page_strip);
    }
    if single && layout.sidebar_visible {
        let height = if captions_in_sidebar {
            (layout.sidebar_caption_row + metrics.sidebar_padding / 2.0 + layout.chrome_row_height)
                .min(layout.sidebar.height)
        } else if titlebar.enabled {
            native_height.min(layout.sidebar.height)
        } else {
            frame::DRAG_STRIP_HEIGHT
                .min(metrics.sidebar_padding)
                .min(layout.sidebar.height)
        };
        let strip = Rect {
            height,
            ..layout.sidebar
        };
        if !strip.is_empty() {
            layout.push_drag_region(strip);
        }
    }
    if layout.toolbar_visible && !layout.toolbar.is_empty() {
        layout.push_drag_region(layout.toolbar);
    }
}

/// Puts the window buttons into the sidebar's header, or into a row above it
/// when the header's own buttons need the width.
fn place_captions_in_sidebar(layout: &mut ShellLayout, metrics: &ChromeMetrics) {
    let header_width = 2.0 * metrics.sidebar_padding + 5.0 * metrics.button_extent();
    let caption_inset = layout.system_look.metrics().caption_inset();
    let shares_header = layout.sidebar.width >= header_width + caption_inset;
    let height = if shares_header {
        layout.chrome_row_height
    } else {
        metrics.strip_tab_height
    };
    layout.sidebar_caption_row = if shares_header { 0.0 } else { height };
    let row = Rect {
        y: layout.sidebar.y + metrics.sidebar_padding / 2.0,
        height,
        ..layout.sidebar
    };
    layout.captions = DrawnCaptions::in_bar(CaptionHome::Sidebar, row, layout.system_look);
}

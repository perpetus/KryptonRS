//! Vertical sidebar and toolbar placement.

use crate::core::geometry::Rect;
use crate::layout::shell_layout::{
    ShellLayout, ShellLayoutInput, clamp_sidebar_width, client_bounds, compact_target, frameless,
    fullscreen, page_frame_margin, page_frame_radius, place_compact_surfaces,
};
use crate::metrics::{compact, sidebar, tabs, window as frame};
use crate::model::{
    layout::{CompactMode, LayoutFlag, LayoutPrefs, ToolbarLayout, browser_layout_of},
    window::WindowState,
};

pub(super) fn compute_vertical_layout(
    layout: &mut ShellLayout,
    window: &WindowState,
    prefs: &LayoutPrefs,
    input: ShellLayoutInput,
) {
    let metrics = input.look.metrics();
    let titlebar = input.native_titlebar;
    let flags = prefs.flags;
    let client = client_bounds(window);
    layout.look = input.look;
    layout.native_titlebar = titlebar;
    layout.sidebar_on_right = flags.has(LayoutFlag::SidebarRight);
    layout.toolbar_layout = browser_layout_of(flags);
    let single = layout.toolbar_layout == ToolbarLayout::Single;
    layout.caption_overlay = single && titlebar.enabled && !layout.sidebar_on_right;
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
            !layout.sidebar_on_right || frameless || layout.compact_mode != CompactMode::Off
        } else {
            compact_toolbar
        };
    }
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
        if titlebar.enabled {
            let left =
                (client.x + titlebar.left_inset).clamp(layout.toolbar.x, layout.toolbar.right());
            let right = (client.right() - titlebar.right_inset).clamp(left, layout.toolbar.right());
            layout.toolbar.x = left;
            layout.toolbar.width = right - left;
        }
    }

    // The input strips fit into the page margin. A reveal leaves the page in place.
    let reserved_caption = if layout.caption_overlay || compact_toolbar {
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
        let caption_offset = if shares_caption_edge && !layout.single_frameless {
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
            || ((frameless || layout.sidebar_on_right) && layout.caption_visible)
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
    if has_toolbar && !layout.sidebar_on_right && (sidebar_reserved || layout.sidebar_icon_only) {
        let slot_end = if sidebar_reserved {
            layout.card.x
        } else {
            client.x + width
        };
        layout.toolbar_sidebar_slot_width = (slot_end - layout.toolbar.x).max(0.0);
    } else if has_toolbar && layout.sidebar_on_right && !layout.sidebar_icon_only {
        layout.toolbar_sidebar_slot_width = (layout.card.x - layout.toolbar.x).max(0.0);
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
    }

    // Views hit-test blank toolbar and sidebar surfaces for window movement.
    let reserve_caption = titlebar.enabled && (!layout.caption_overlay || layout.caption_visible);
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
        let height = if titlebar.enabled {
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

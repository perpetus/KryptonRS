//! Shared window geometry and floating chrome placement.

use crate::core::{flags::Flags, geometry::Rect};
use crate::layout::{
    drawn_captions::{CaptionHome, DrawnCaptions, beside_captions},
    horizontal_layout::compute_horizontal_layout,
    vertical_layout::compute_vertical_layout,
};
use crate::metrics::{compact, look::ChromeMetrics, quick_window, sidebar, window as frame};
use crate::model::{
    layout::{
        CompactMode, LayoutFlag, LayoutPrefs, PageMargins, SidebarMode, SidebarToggle, TabLayout,
        ToolbarLayout, browser_layout_of, tab_layout_of,
    },
    look::ResolvedLook,
    window::{NativeTitleBarMetrics, WindowFlag, WindowState},
};

/// Window regions in client DIPs. Only revealed floating chrome may cover the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellLayout {
    /// The look whose sizes placed these regions.
    pub look: ResolvedLook,
    /// The look of the desktop, which every look's window buttons keep.
    pub system_look: ResolvedLook,
    pub caption_reveal: Rect,
    pub caption_strip: Rect,
    pub caption_overlay: bool,
    pub caption_visible: bool,
    pub single_frameless: bool,
    pub quick: bool,
    pub address_only: bool,
    pub tabs: TabLayout,
    pub navigation: Rect,
    pub tab_strip: Rect,
    pub tab_strip_visible: bool,
    pub centered_address: bool,
    pub native_titlebar: NativeTitleBarMetrics,
    /// Where the interface draws the window buttons.
    pub captions: DrawnCaptions,
    /// The row above the sidebar's header for window buttons that don't fit
    /// into it.
    pub sidebar_caption_row: f32,
    /// A hidden sidebar may still have a thin reveal strip.
    pub sidebar: Rect,
    /// The island includes the shadow. The hover region reaches the window edge.
    pub sidebar_island: Rect,
    pub sidebar_hover: Rect,
    pub sidebar_visible: bool,
    pub sidebar_visibility_overridden: bool,
    pub sidebar_overlays: bool,
    pub sidebar_creating_space: bool,
    pub sidebar_on_right: bool,
    pub sidebar_width: f32,
    pub sidebar_icon_only: bool,
    pub narrow_sidebar_rail: bool,
    /// Leading toggle or navigation alignment slot.
    pub toolbar_sidebar_slot_width: f32,
    pub sidebar_tabs_outset: f32,
    /// Negative when the sidebar does not share its edge with the page.
    pub sidebar_page_row_inset: f32,
    pub toolbar: Rect,
    pub seamless_toolbar: bool,
    pub joined_captions: bool,
    pub seamless_band: Rect,
    /// The toolbar's controls, where they don't fill it.
    pub toolbar_controls: Rect,
    pub toolbar_island: Rect,
    pub toolbar_hover: Rect,
    pub toolbar_visible: bool,
    pub toolbar_overlays: bool,
    pub toolbar_layout: ToolbarLayout,
    pub compact_mode: CompactMode,
    pub card: Rect,
    pub card_radius: f32,
    /// The chat beside the page. Empty without one.
    pub chat_panel: Rect,
    /// The chat covers the page.
    pub chat_page: bool,
    pub(super) drag_regions: [Rect; 3],
    pub(super) drag_region_count: usize,
    /// Matches the native caption band when the window supplies one.
    pub chrome_row_height: f32,
}

impl Default for ShellLayout {
    fn default() -> Self {
        let empty = Rect::default();
        Self {
            look: ResolvedLook::Windows,
            system_look: ResolvedLook::Windows,
            caption_reveal: empty,
            caption_strip: empty,
            caption_overlay: false,
            caption_visible: false,
            single_frameless: false,
            quick: false,
            address_only: false,
            tabs: TabLayout::Vertical,
            navigation: empty,
            tab_strip: empty,
            tab_strip_visible: false,
            centered_address: false,
            native_titlebar: NativeTitleBarMetrics::default(),
            captions: DrawnCaptions::default(),
            sidebar_caption_row: 0.0,
            sidebar: empty,
            sidebar_island: empty,
            sidebar_hover: empty,
            sidebar_visible: false,
            sidebar_visibility_overridden: false,
            sidebar_overlays: false,
            sidebar_creating_space: false,
            sidebar_on_right: false,
            sidebar_width: 0.0,
            sidebar_icon_only: false,
            narrow_sidebar_rail: false,
            toolbar_sidebar_slot_width: 0.0,
            sidebar_tabs_outset: 0.0,
            sidebar_page_row_inset: -1.0,
            toolbar: empty,
            seamless_toolbar: false,
            joined_captions: false,
            seamless_band: empty,
            toolbar_controls: empty,
            toolbar_island: empty,
            toolbar_hover: empty,
            toolbar_visible: false,
            toolbar_overlays: false,
            toolbar_layout: ToolbarLayout::Multiple,
            compact_mode: CompactMode::Off,
            card: empty,
            card_radius: 0.0,
            chat_panel: empty,
            chat_page: false,
            drag_regions: [empty; 3],
            drag_region_count: 0,
            chrome_row_height: 0.0,
        }
    }
}

impl ShellLayout {
    /// Whether vertical chrome has a separate top toolbar.
    #[must_use]
    pub const fn vertical_top_toolbar(&self) -> bool {
        !self.quick
            && matches!(self.tabs, TabLayout::Vertical)
            && !matches!(self.toolbar_layout, ToolbarLayout::Single)
    }

    /// Whether the horizontal toolbar overlays the page when revealed.
    #[must_use]
    pub const fn horizontal_compact(&self) -> bool {
        !matches!(self.tabs, TabLayout::Vertical)
            && matches!(self.compact_mode, CompactMode::HideToolbar)
    }

    /// Shared window move regions. Views exclude their interactive controls.
    #[must_use]
    pub fn drag_area(&self) -> &[Rect] {
        self.drag_regions.split_at(self.drag_region_count).0
    }

    pub(super) fn push_drag_region(&mut self, region: Rect) {
        if let Some(slot) = self.drag_regions.get_mut(self.drag_region_count) {
            *slot = region;
            self.drag_region_count += 1;
        }
    }
}

/// Use native captions without reserving a page title row in compact mode.
#[must_use]
pub fn frameless(flags: Flags<LayoutFlag>) -> bool {
    flags.has(LayoutFlag::CompactMode) && flags.has(LayoutFlag::FramelessMode)
}

/// The frameless single-sidebar arrangement owns one navigation reveal.
#[must_use]
pub fn single_frameless(flags: Flags<LayoutFlag>) -> bool {
    frameless(flags)
        && tab_layout_of(flags) == TabLayout::Vertical
        && browser_layout_of(flags) == ToolbarLayout::Single
}

/// Resolve page margin preferences in the source priority order.
#[must_use]
pub fn page_margins_of(flags: Flags<LayoutFlag>) -> PageMargins {
    if flags.has(LayoutFlag::MinimalMargins) {
        PageMargins::Minimal
    } else if flags.has(LayoutFlag::CompactPageBorders) {
        PageMargins::Compact
    } else {
        PageMargins::Standard
    }
}

/// Page frame inset, limited so a tiny client can still contain the frame.
#[must_use]
pub fn page_frame_margin(client: Rect, flags: Flags<LayoutFlag>) -> f32 {
    if flags.has(LayoutFlag::SquareFrame) {
        return 0.0;
    }
    let margin = if frameless(flags) {
        frame::MINIMAL_PAGE_MARGIN
    } else {
        match page_margins_of(flags) {
            PageMargins::Minimal => frame::MINIMAL_PAGE_MARGIN,
            PageMargins::Compact => frame::COMPACT_PAGE_MARGIN,
            PageMargins::Standard => frame::WINDOW_MARGIN,
        }
    };
    margin.min(client.width / 2.0).min(client.height / 2.0)
}

/// Page corner radius after applying frame mode and margins.
#[must_use]
pub fn page_frame_radius(flags: Flags<LayoutFlag>, metrics: &ChromeMetrics) -> f32 {
    if flags.has(LayoutFlag::SquareFrame) {
        0.0
    } else if frameless(flags) || page_margins_of(flags) == PageMargins::Minimal {
        metrics.minimal_page_radius
    } else if flags.has(LayoutFlag::CompactPageBorders) {
        metrics.compact_page_radius
    } else {
        metrics.card_radius
    }
}

/// A drag toward the content enlarges the sidebar on either window edge.
#[must_use]
pub const fn sidebar_width_after_drag(initial_width: f32, delta: f32, on_right: bool) -> f32 {
    initial_width + if on_right { -delta } else { delta }
}

/// Translate compact-mode preferences to the surfaces that can be revealed.
#[must_use]
pub fn compact_target(flags: Flags<LayoutFlag>, toolbar_layout: ToolbarLayout) -> CompactMode {
    if !flags.has(LayoutFlag::CompactMode) {
        return CompactMode::Off;
    }
    if tab_layout_of(flags) != TabLayout::Vertical {
        return CompactMode::HideToolbar;
    }
    let explicit = flags.has(LayoutFlag::CompactTargetsExplicit);
    let sidebar = flags.has(LayoutFlag::CompactHideSidebar);
    let toolbar = flags.has(LayoutFlag::CompactHideToolbar);
    if toolbar_layout == ToolbarLayout::Single {
        // Navigation shares the sidebar unless the window has a separate
        // frameless caption reveal.
        return match (frameless(flags), !explicit || sidebar) {
            (true, true) => CompactMode::HideBoth,
            (true, false) => CompactMode::HideToolbar,
            (false, true) => CompactMode::HideSidebar,
            (false, false) => CompactMode::Off,
        };
    }
    match (sidebar, toolbar) {
        (true, true) => CompactMode::HideBoth,
        (_, true) => CompactMode::HideToolbar,
        (false, false) if explicit => CompactMode::Off,
        _ => CompactMode::HideSidebar,
    }
}

/// Select a persistent vertical layout and clear transient sidebar flags.
#[must_use]
pub fn with_browser_layout(
    mut flags: Flags<LayoutFlag>,
    layout: ToolbarLayout,
) -> Flags<LayoutFlag> {
    flags.set(LayoutFlag::ToolbarSingle, layout == ToolbarLayout::Single);
    flags.set(
        LayoutFlag::ToolbarCollapsed,
        layout == ToolbarLayout::Collapsed,
    );
    flags.set(
        LayoutFlag::SidebarIconOnly,
        layout == ToolbarLayout::Collapsed,
    );
    flags.set(LayoutFlag::SidebarAutohide, false);
    flags.set(LayoutFlag::SidebarCollapsed, false);
    flags
}

/// Resolve the sidebar mode. A fully hidden sidebar behaves like a
/// floating sidebar that cannot be revealed until its toggle is pressed.
#[must_use]
pub fn sidebar_mode_of(flags: Flags<LayoutFlag>) -> SidebarMode {
    if flags.has(LayoutFlag::SidebarAutohide) || flags.has(LayoutFlag::SidebarCollapsed) {
        SidebarMode::Floating
    } else if flags.has(LayoutFlag::SidebarIconOnly) || flags.has(LayoutFlag::ToolbarCollapsed) {
        SidebarMode::Collapsed
    } else {
        SidebarMode::Expanded
    }
}

/// Select the sidebar mode while preserving independent settings.
#[must_use]
pub fn with_sidebar_mode(mut flags: Flags<LayoutFlag>, mode: SidebarMode) -> Flags<LayoutFlag> {
    match mode {
        SidebarMode::Collapsed => with_browser_layout(flags, ToolbarLayout::Collapsed),
        SidebarMode::Expanded => {
            let layout = if browser_layout_of(flags) == ToolbarLayout::Single {
                ToolbarLayout::Single
            } else {
                ToolbarLayout::Multiple
            };
            with_browser_layout(flags, layout)
        }
        SidebarMode::Floating => {
            flags.set(LayoutFlag::SidebarAutohide, true);
            flags.set(LayoutFlag::SidebarIconOnly, false);
            flags.set(LayoutFlag::SidebarCollapsed, false);
            flags.set(LayoutFlag::ToolbarCollapsed, false);
            flags
        }
    }
}

/// Resolve the next sidebar mode for the selected toggle.
#[must_use]
pub const fn next_sidebar_mode(mode: SidebarMode, toggle: SidebarToggle) -> SidebarMode {
    match (mode, toggle) {
        (SidebarMode::Expanded, _) => SidebarMode::Collapsed,
        (SidebarMode::Collapsed, SidebarToggle::Collapse) | (SidebarMode::Floating, _) => {
            SidebarMode::Expanded
        }
        (SidebarMode::Collapsed, _) => SidebarMode::Floating,
    }
}

/// The single-sidebar layout reserves space for three caption buttons when it draws them.
#[must_use]
pub fn min_sidebar_width(
    flags: Flags<LayoutFlag>,
    native_titlebar: bool,
    metrics: &ChromeMetrics,
) -> f32 {
    if browser_layout_of(flags) == ToolbarLayout::Single && !native_titlebar {
        (sidebar::CAPTION_ROW_MIN_WIDTH + metrics.caption_width()).max(metrics.sidebar_min_width)
    } else {
        metrics.sidebar_min_width
    }
}

/// Round an expanded sidebar width to whole DIPs and keep it in range.
#[must_use]
pub fn clamp_sidebar_width(
    width: f32,
    flags: Flags<LayoutFlag>,
    native_titlebar: bool,
    metrics: &ChromeMetrics,
) -> f32 {
    let minimum = min_sidebar_width(flags, native_titlebar, metrics);
    width
        .round()
        .clamp(minimum, minimum.max(sidebar::MAX_WIDTH))
}

/// Transient chrome state and window measurements supplied by the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellLayoutInput {
    pub look: ResolvedLook,
    pub system_look: ResolvedLook,
    pub sidebar_revealed: bool,
    pub toolbar_revealed: bool,
    pub native_titlebar: NativeTitleBarMetrics,
    pub tab_count: usize,
    pub show_shadows: bool,
    pub quick_address_only: bool,
    pub sidebar_visibility: Option<bool>,
    pub sidebar_creating_space: bool,
}

impl Default for ShellLayoutInput {
    fn default() -> Self {
        Self {
            look: ResolvedLook::Windows,
            system_look: ResolvedLook::Windows,
            sidebar_revealed: false,
            toolbar_revealed: false,
            native_titlebar: NativeTitleBarMetrics::default(),
            tab_count: 0,
            show_shadows: true,
            quick_address_only: false,
            sidebar_visibility: None,
            sidebar_creating_space: false,
        }
    }
}

/// Whether this window may show or hide its sidebar apart from the saved
/// layout: only an ordinary, laid-out window with vertical tabs has one.
#[must_use]
pub fn can_override_sidebar(window: &WindowState, prefs: &LayoutPrefs) -> bool {
    let blocked = Flags::from(WindowFlag::Quick)
        | WindowFlag::Fullscreen.into()
        | WindowFlag::TabFullscreen.into();
    tab_layout_of(prefs.flags) == TabLayout::Vertical
        && !window.flags.has_any(blocked)
        && !window.client.is_empty()
}

/// Compute the shell geometry for Quick Window, horizontal or vertical chrome.
#[must_use]
pub fn compute_layout(
    window: &WindowState,
    prefs: &LayoutPrefs,
    input: ShellLayoutInput,
) -> ShellLayout {
    if window.flags.has(WindowFlag::Quick) {
        return quick_layout(window, input);
    }
    if tab_layout_of(prefs.flags) != TabLayout::Vertical {
        return compute_horizontal_layout(window, prefs, input);
    }
    let mut layout = ShellLayout::default();
    compute_vertical_layout(&mut layout, window, prefs, input);
    layout
}

pub(super) fn client_bounds(window: &WindowState) -> Rect {
    Rect {
        width: window.client.width.max(0.0),
        height: window.client.height.max(0.0),
        ..window.client
    }
}

pub(super) fn fullscreen(window: &WindowState) -> bool {
    window.flags.has(WindowFlag::Fullscreen) || window.flags.has(WindowFlag::TabFullscreen)
}

fn quick_layout(window: &WindowState, input: ShellLayoutInput) -> ShellLayout {
    let address_only = input.quick_address_only;
    let mut layout = ShellLayout {
        look: input.look,
        system_look: input.system_look,
        quick: true,
        address_only,
        card: window.client,
        ..ShellLayout::default()
    };
    if layout.card.is_empty() || fullscreen(window) {
        return layout;
    }
    let height = if address_only {
        layout.card.height
    } else {
        quick_window::BAR_HEIGHT.min(layout.card.height)
    };
    layout.toolbar = Rect {
        height,
        ..layout.card
    };
    layout.navigation = layout.toolbar;
    layout.toolbar_island = layout.toolbar;
    layout.toolbar_visible = true;
    layout.chrome_row_height = height;
    layout.card.y += height;
    layout.card.height -= height;
    layout.push_drag_region(layout.toolbar);
    layout
}

/// Place floating chrome and its shadow and hover bounds without changing the page bounds.
pub fn place_compact_surfaces(
    layout: &mut ShellLayout,
    client: Rect,
    flags: Flags<LayoutFlag>,
    show_shadows: bool,
) {
    let preferred_inset = if frameless(flags) {
        frame::MINIMAL_PAGE_MARGIN
    } else if flags.has(LayoutFlag::SquareFrame) {
        compact::NO_PADDING_FLOAT_INSET
    } else {
        compact::FLOAT_INSET
    };
    let inset = preferred_inset
        .min(client.width / 4.0)
        .min(client.height / 4.0);
    let shadow_bounds = |surface: Rect, available: Rect| {
        if !show_shadows || surface.is_empty() {
            return surface;
        }
        let padding = compact::SHADOW_PADDING;
        let x = available.x.max(surface.x - padding);
        let y = available.y.max(surface.y - padding);
        Rect {
            x,
            y,
            width: available.right().min(surface.right() + padding) - x,
            height: available.bottom().min(surface.bottom() + padding) - y,
        }
    };

    layout.toolbar_island = layout.toolbar;
    layout.toolbar_hover = layout.toolbar;
    if layout.toolbar_overlays && !layout.toolbar.is_empty() {
        let slot = Rect {
            x: layout.toolbar.x,
            width: layout.toolbar.width,
            ..client
        };
        if layout.horizontal_compact() {
            layout.toolbar_island = shadow_bounds(layout.toolbar, slot);
            let leeway = compact::TOP_HOVER_LEEWAY;
            layout.toolbar_hover = layout.toolbar.inset_edges(-leeway, 0.0, -leeway, -leeway);
            return;
        }
        let horizontal = inset.min(slot.width / 4.0);
        layout.toolbar.x += horizontal;
        layout.toolbar.y += inset / 2.0;
        layout.toolbar.width -= 2.0 * horizontal;
        layout.toolbar.height = layout
            .toolbar
            .height
            .min((client.bottom() - inset / 2.0 - layout.toolbar.y).max(0.0));
        layout.toolbar_island = shadow_bounds(layout.toolbar, slot);
        layout.toolbar_hover = Rect {
            height: layout.toolbar_island.bottom() - slot.y,
            ..slot
        };
    }

    layout.sidebar_island = layout.sidebar;
    layout.sidebar_hover = layout.sidebar;
    if layout.sidebar_overlays && !layout.sidebar.is_empty() {
        // Keep both floating islands disjoint, including the shadow padding.
        let toolbar_bottom = if layout.toolbar_island.is_empty() {
            client.y
        } else {
            layout.toolbar_island.bottom()
        };
        let y = layout.sidebar.y.max(toolbar_bottom);
        let slot = Rect {
            y,
            height: (client.bottom() - y).max(0.0),
            ..client
        };
        layout.sidebar.width = layout.sidebar.width.min(client.width - 2.0 * inset);
        layout.sidebar.x = if layout.sidebar_on_right {
            client.right() - inset - layout.sidebar.width
        } else {
            client.x + inset
        };
        layout.sidebar.y = y + (inset / 2.0).min(slot.height / 2.0);
        layout.sidebar.height = (slot.bottom() - inset / 2.0 - layout.sidebar.y).max(0.0);
        layout.sidebar_island = shadow_bounds(layout.sidebar, slot);
        let (left, right) = if layout.sidebar_on_right {
            (layout.sidebar_island.x, client.right())
        } else {
            (client.x, layout.sidebar_island.right())
        };
        layout.sidebar_hover = Rect {
            x: left,
            width: right - left,
            ..slot
        };
    }
}

/// Align the toolbar fill to the page while retaining its native controls and hit targets.
#[expect(
    clippy::float_cmp,
    reason = "The exact shared edge identifies the native title drag region"
)]
pub fn join_toolbar_to_page(layout: &mut ShellLayout, client: Rect, frame_margin: f32) {
    if !layout.toolbar_visible
        || layout.toolbar_overlays
        || layout.toolbar.is_empty()
        || layout.card.is_empty()
    {
        return;
    }
    let band_left = layout.card.x.ceil();
    let band_right = layout.card.right().floor();
    if band_right <= band_left {
        return;
    }

    let vertical = layout.tabs == TabLayout::Vertical;
    let classic = layout.tabs == TabLayout::Classic;
    let old_toolbar = layout.toolbar;
    let drawn = layout.captions.home == CaptionHome::Toolbar;
    let row = if vertical {
        // The joined row draws its own captions within the native title band.
        Rect {
            x: client.x + frame_margin,
            width: (client.width - 2.0 * frame_margin).max(0.0),
            ..layout.toolbar
        }
    } else {
        layout.navigation
    };
    let band_top = if classic { row.y } else { row.y + frame_margin };
    let join = (band_top + row.height).ceil();
    if join >= layout.card.bottom() {
        return;
    }

    let band_width = band_right - band_left;
    let old_controls = if drawn {
        layout.toolbar_controls
    } else {
        old_toolbar
    };
    layout.toolbar_controls = Rect {
        x: if vertical { row.x } else { band_left },
        y: band_top,
        width: if vertical { row.width } else { band_width },
        height: row.height,
    };
    if drawn && !classic {
        // The buttons move with the row that holds them.
        let bar = Rect {
            y: band_top,
            height: row.height,
            ..client.inset_edges(frame_margin, 0.0, frame_margin, 0.0)
        };
        layout.captions = DrawnCaptions::in_bar(CaptionHome::Toolbar, bar, layout.system_look);
        if vertical {
            layout.toolbar_controls =
                beside_captions(layout.toolbar_controls, layout.native_titlebar);
        }
    }
    if !vertical {
        let beside = if drawn && !classic {
            beside_captions(layout.toolbar_controls, layout.native_titlebar)
        } else {
            row
        };
        let left = band_left.max(beside.x);
        let right = band_right.min(beside.right());
        layout.navigation = Rect {
            x: left,
            y: band_top,
            width: (right - left).max(0.0),
            height: row.height,
        };
        // Classic's tab strip stays on the window backdrop.
        if !classic {
            layout.tab_strip = layout.navigation;
        }
    }

    let old_drag_regions = layout.drag_regions;
    let old_drag_count = layout.drag_region_count;
    layout.drag_region_count = 0;
    for &region in old_drag_regions.split_at(old_drag_count).0 {
        if region != old_toolbar
            && !(region.y == old_toolbar.bottom()
                && region.y < layout.card.y
                && region.x >= layout.card.x
                && region.right() <= layout.card.right())
        {
            layout.push_drag_region(region);
        }
    }

    layout.seamless_band = Rect {
        x: band_left,
        y: band_top,
        width: band_width,
        height: join - band_top,
    };
    if vertical {
        if layout.toolbar_sidebar_slot_width > 0.0 {
            let slot_end = if layout.sidebar_icon_only {
                old_controls.x + layout.toolbar_sidebar_slot_width
            } else {
                band_left
            };
            layout.toolbar_sidebar_slot_width = (slot_end - layout.toolbar_controls.x).max(0.0);
        }
        // A region past the fixed capacity is dropped. Keep the bar before the margin above it.
        layout.push_drag_region(Rect { y: band_top, ..row });
        if frame_margin > 0.0 {
            layout.push_drag_region(Rect {
                y: old_toolbar.y,
                height: frame_margin,
                ..row
            });
        }
        layout.toolbar = Rect {
            y: band_top,
            height: join - band_top,
            ..row
        };
        // Keep the sidebar and its shadow below the continuous toolbar hit surface.
        for bounds in [
            &mut layout.sidebar,
            &mut layout.sidebar_island,
            &mut layout.sidebar_hover,
        ] {
            if !bounds.is_empty() && bounds.y < join {
                bounds.height = (bounds.bottom() - join).max(0.0);
                bounds.y = join;
            }
        }
    } else {
        layout.toolbar.height = join - old_toolbar.y;
        layout.push_drag_region(layout.toolbar);
    }
    layout
        .drag_regions
        .split_at_mut(layout.drag_region_count)
        .1
        .fill(Rect::default());
    layout.card = Rect {
        x: band_left,
        y: join,
        width: band_width,
        height: layout.card.bottom() - join,
    };
    layout.toolbar_island = layout.toolbar;
    layout.toolbar_hover = layout.toolbar;
    layout.seamless_toolbar = true;
    layout.joined_captions = vertical && !drawn;
}

//! The miniature windows on the layout cards in Settings and onboarding
//! (`layout_preview.cpp:15-204`).
//!
//! Each one lays out a window in its default form with the shared layout
//! rules, then stands plain shapes in for the controls.

use kr_core::{
    core::geometry::Rect,
    layout::{
        horizontal_layout::{
            compact_address_width, horizontal_tab_height, horizontal_tab_widths_for,
        },
        shell_layout::{ShellLayout, ShellLayoutInput, compute_layout},
    },
    metrics::{favorites, sidebar, tabs, toolbar},
    model::{
        layout::{LayoutPrefs, TabLayout},
        look::ResolvedLook,
        settings::LayoutChoice,
        window::WindowState,
    },
    presentation::settings::layout::select_layout,
};
use kr_ui::{
    LayoutPreviewSpec, PreviewBlock, PreviewFill, PreviewRect, Radii, Spacing,
    tokens::settings::SETTINGS_LAYOUT_PREVIEW as PREVIEW,
};

const SPACING: Spacing = Spacing::KRYPTON;
const RADII: Radii = Radii::KRYPTON;
const NAVIGATION_BUTTONS: usize = 3;
const DEMO_TABS: usize = 3;

/// Draws the window a layout card stands for.
pub(crate) fn layout_diagram(choice: LayoutChoice) -> LayoutPreviewSpec {
    let bounds = Rect {
        width: PREVIEW.width,
        height: PREVIEW.height,
        ..Rect::default()
    };
    let window = WindowState {
        client: bounds.inset(PREVIEW.inset.into()),
        ..WindowState::default()
    };
    let layout = compute_layout(
        &window,
        &select_layout(LayoutPrefs::default(), choice),
        ShellLayoutInput {
            tab_count: DEMO_TABS,
            ..ShellLayoutInput::default()
        },
    );

    let mut diagram = Diagram::default();
    diagram.mark(bounds, PREVIEW.window_radius, PreviewFill::Page);
    if layout.sidebar_visible {
        diagram.sidebar(&layout);
    }
    if layout.toolbar_visible {
        diagram.top_bar(&layout);
    }
    diagram.block(
        bounds,
        PREVIEW.window_radius,
        PreviewFill::None,
        PREVIEW.frame_stroke,
    );
    LayoutPreviewSpec {
        blocks: diagram.blocks,
    }
}

/// How a demo tab is drawn.
#[derive(Clone, Copy)]
struct DemoTab {
    active: bool,
    icon_only: bool,
}

#[derive(Default)]
struct Diagram {
    blocks: Vec<PreviewBlock>,
}

impl Diagram {
    fn block(&mut self, rect: Rect, radius: f32, fill: PreviewFill, stroke_width: f32) {
        self.blocks.push(PreviewBlock {
            rect: PreviewRect::new(rect.x, rect.y, rect.width, rect.height),
            radius,
            fill,
            stroke_width,
        });
    }

    /// A shape without an outline: an icon, a line of text or the page.
    fn mark(&mut self, rect: Rect, radius: f32, fill: PreviewFill) {
        self.block(rect, radius, fill, 0.0);
    }

    fn outlined(&mut self, rect: Rect, radius: f32, fill: PreviewFill) {
        self.block(rect, radius, fill, PREVIEW.chrome_stroke);
    }

    fn chrome(&mut self, rect: Rect) {
        self.outlined(rect, PREVIEW.chrome_radius, PreviewFill::Chrome);
    }

    /// The navigation row, with the tabs in a strip of their own or, in
    /// Compact, after the address field.
    fn top_bar(&mut self, layout: &ShellLayout) {
        let combined = layout.tabs == TabLayout::Compact;
        let row = if layout.tabs == TabLayout::Vertical {
            layout.toolbar
        } else {
            layout.navigation
        };
        let rest = self.toolbar(row, combined);
        if !layout.tab_strip_visible {
            return;
        }
        if combined {
            self.tab_strip(rest);
        } else {
            self.chrome(layout.tab_strip);
            self.tab_strip(layout.tab_strip);
        }
    }

    /// Navigation buttons and the address field. Returns the rest of the row.
    fn toolbar(&mut self, row: Rect, combined: bool) -> Rect {
        self.chrome(row);
        let mut x = row.x + tabs::PADDING;
        for _ in 0..NAVIGATION_BUTTONS {
            let icon = centered(row, x, tabs::ICON_SIZE, tabs::ICON_SIZE);
            self.mark(icon, tabs::ICON_SIZE / 2.0, PreviewFill::Mark);
            x += toolbar::BUTTON_SIZE;
        }
        let available = row.right() - x - tabs::PADDING;
        let address = if combined {
            let minimum_address = 2.0 * (toolbar::BUTTON_SIZE + toolbar::FIELD_PADDING);
            let minimum_tabs = tabs::PADDING
                + tabs::ICON_SIZE
                + tabs::ICON_GAP
                + tabs::CLOSE_BUTTON_SIZE
                + toolbar::BUTTON_SIZE;
            compact_address_width(available, minimum_address, minimum_tabs)
        } else {
            available
        };
        let height = f32::from(SPACING.field_height).min(row.height);
        self.outlined(
            centered(row, x, address, height),
            RADII.pill.into(),
            PreviewFill::Control,
        );
        x += address + tabs::ICON_GAP;
        Rect {
            x,
            width: (row.right() - x).max(0.0),
            ..row
        }
    }

    fn tab_strip(&mut self, row: Rect) {
        let widths = horizontal_tab_widths_for(row.width, DEMO_TABS, true);
        let height = horizontal_tab_height(row.height, ResolvedLook::Windows.metrics());
        let mut x = row.x + tabs::INSET;
        for index in 0..DEMO_TABS {
            let active = index == 0;
            let width = if active {
                widths.active
            } else {
                widths.inactive
            };
            self.tab(
                centered(row, x, width, height),
                DemoTab {
                    active,
                    icon_only: false,
                },
            );
            x += width + 2.0 * tabs::INSET;
        }
    }

    fn tab(&mut self, bounds: Rect, tab: DemoTab) {
        let (fill, ink) = if tab.active {
            (PreviewFill::Active, PreviewFill::Page)
        } else {
            (PreviewFill::Control, PreviewFill::Mark)
        };
        self.outlined(bounds, RADII.tab.into(), fill);
        let size = tabs::ICON_SIZE;
        if tab.icon_only {
            self.icon(bounds, ink);
            return;
        }
        let x = bounds.x + tabs::PADDING;
        self.mark(centered(bounds, x, size, size), tabs::GAP, ink);
        let x = x + size + tabs::ICON_GAP;
        let width = (bounds.right() - x) * PREVIEW.tab_label_fraction;
        self.text(bounds, x, width, ink);
    }

    /// A site icon in the middle of its tile.
    fn icon(&mut self, tile: Rect, ink: PreviewFill) {
        let size = tabs::ICON_SIZE;
        let x = tile.x + (tile.width - size) / 2.0;
        self.mark(centered(tile, x, size, size), tabs::GAP, ink);
    }

    fn text(&mut self, row: Rect, x: f32, width: f32, ink: PreviewFill) {
        let height = PREVIEW.mark_height;
        self.mark(centered(row, x, width, height), height / 2.0, ink);
    }

    /// The address field when no toolbar holds it, the Space's name, a row of
    /// Essentials and the tabs.
    fn sidebar(&mut self, layout: &ShellLayout) {
        let bounds = layout.sidebar;
        self.chrome(bounds);
        let rail = layout.sidebar_icon_only;
        let padding = if rail {
            sidebar::COLLAPSED_PADDING
        } else {
            sidebar::PADDING
        };
        let header = layout.chrome_row_height;
        let mut row = Rect {
            x: bounds.x + padding,
            y: bounds.y + header,
            width: bounds.width - 2.0 * padding,
            height: header,
        };
        if !layout.toolbar_visible {
            let field = Rect {
                height: f32::from(SPACING.pill_height).min(header),
                ..row
            };
            self.outlined(field, RADII.pill.into(), PreviewFill::Control);
            row.y += header;
        }
        if !rail {
            row.height = SPACING.workspace_height.into();
            let width = row.width * PREVIEW.space_label_fraction;
            self.text(row, row.x + tabs::PADDING, width, PreviewFill::Mark);
            row.y += row.height;
        }
        row.y = self.essentials(row, rail) + f32::from(SPACING.section_gap);
        row.height = tabs::HEIGHT;
        for index in 0..DEMO_TABS {
            self.tab(
                row,
                DemoTab {
                    active: index == 0,
                    icon_only: rail,
                },
            );
            row.y += tabs::HEIGHT + 2.0 * tabs::GAP;
        }
    }

    /// One row of tiles, or a column of them in the icon rail. Returns where
    /// they end.
    fn essentials(&mut self, area: Rect, rail: bool) -> f32 {
        let count = SPACING.favorite_columns;
        let (width, height) = if rail {
            (area.width, area.width)
        } else {
            let columns = count as f32;
            let gaps = (columns - 1.0) * favorites::GAP;
            (
                (area.width - gaps) / columns,
                f32::from(SPACING.favorite_height),
            )
        };
        let mut tile = Rect {
            width,
            height,
            ..area
        };
        let mut end = area.y;
        for _ in 0..count {
            self.outlined(tile, RADII.favorite.into(), PreviewFill::Control);
            self.icon(tile, PreviewFill::Mark);
            end = tile.bottom();
            if rail {
                tile.y += height + favorites::GAP;
            } else {
                tile.x += width + favorites::GAP;
            }
        }
        end
    }
}

/// A box at `x`, centred on the row's height.
const fn centered(row: Rect, x: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y: row.y + (row.height - height) / 2.0,
        width,
        height,
    }
}

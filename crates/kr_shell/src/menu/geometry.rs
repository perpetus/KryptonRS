//! Menu popup sizing, shadow insets, monitor work-area cap, and anchor
//! placement (`menu_presenter.cpp:517-696`, `app_menu.cpp:1712-1897`).

use gpui::{
    App, Bounds, Font, FontWeight, Pixels, TextRun, Window, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::{geometry::Rect, ids::FolderId},
    model::{
        folder::{Folder, MAX_FOLDER_DEPTH},
        menu::{MenuItem, MenuItemType, MenuKind, MenuTree},
        menu_metadata::MenuMetadataFlag,
        space::Space,
    },
    presentation::menus::{
        context_rows::append_context_menu_rows, folder_menu::present_folder_menu,
        page_commands::page_menu_commands,
    },
    state::folder_state::FolderState,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, LookSizes, PopupShadowDepth, PopupShadowInsets, Theme,
    layout_rounding::round_layout,
    tokens::menus::{
        APP_MENU, CONTEXT_MENU, MENU_LINE_HEIGHT, SITE_DATA_MENU, SITE_INFO_MENU_WIDTH,
        SUBMENU_OVERLAP_DIP, TRANSLATION,
    },
};

use crate::chrome::popup_backdrop::PopupBackdropRectPx;

/// The tallest menu while nobody knows how large the screen is.
const UNKNOWN_SCREEN_HEIGHT_DIP: f32 = 758.0;
const MENU_MIN_WIDTH_DIP: f32 = 96.0;
// Rows get the width of their text, and only a very long one is cut off.
const MENU_MAX_WIDTH_DIP: f32 = 640.0;
const MENU_MIN_HEIGHT_DIP: f32 = 40.0;
const MENU_SHADOW_DEPTH: PopupShadowDepth = PopupShadowDepth::Medium { tier: 0 };

/// Returns whether `folder_id` can host one more nested subfolder level.
pub(super) fn can_add_child_folder(folders: &FolderState, folder_id: FolderId) -> bool {
    let mut current = folders.find(folder_id);
    let mut depth = 0;
    while let Some(folder) = current {
        depth += 1;
        if depth >= MAX_FOLDER_DEPTH {
            return false;
        }
        current = folder.parent.and_then(|parent| folders.find(parent));
    }
    depth > 0 && depth < MAX_FOLDER_DEPTH
}

/// Snapshot of what a menu popup is currently presenting at `level`.
#[derive(Clone, Debug)]
pub(crate) enum MenuModel<'a> {
    Browser {
        kind: MenuKind,
        tree: &'a MenuTree,
        level: usize,
        expanded: bool,
        submenu_header: bool,
    },
    Folder {
        folder: &'a Folder,
        can_add_child: bool,
        spaces: &'a [Space],
        level: FolderMenuLevel,
    },
}

/// Active drill-down view inside a local folder right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum FolderMenuLevel {
    #[default]
    Root,
    Live,
    LiveInterval,
    LiveFilter,
    Move,
    MoveWorkspaces,
}

/// Computed DIP & physical-pixel geometry for one menu popup window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MenuGeometry {
    pub(crate) card_width_dip: f32,
    pub(crate) card_height_dip: f32,
    pub(crate) natural_height_dip: f32,
    /// What the screen has room for.
    max_height_dip: f32,
    scale: f32,
    pub(crate) scrolling: bool,
    pub(crate) corner_radius_dip: f32,
    pub(crate) border_thickness_dip: f32,
    pub(crate) shadow_insets: PopupShadowInsets,
    pub(crate) show_shadows: bool,
    pub(crate) tiled: bool,
    pub(crate) panel_app: bool,
    pub(crate) window_width_dip: f32,
    pub(crate) window_height_dip: f32,
    pub(crate) backdrop_rect_px: PopupBackdropRectPx,
}

impl MenuGeometry {
    /// Returns the card's hit-test rectangle in popup-window client DIPs
    /// (excluding transparent outer shadow margins).
    #[must_use]
    pub(crate) fn card_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(self.shadow_insets.left_dip(), self.shadow_insets.top_dip()),
            size(px(self.card_width_dip), px(self.card_height_dip)),
        )
    }

    /// Computes deterministic card, shadow, and backdrop geometry from the
    /// active menu tree/level and the anchor window's monitor work area.
    #[must_use]
    pub(crate) fn compute(model: &MenuModel<'_>, window: &Window, cx: &App) -> Self {
        Self::compute_with_plugin_rows(model, 0.0, window, cx)
    }

    pub(crate) fn compute_with_plugin_rows(
        model: &MenuModel<'_>,
        plugin_height: f32,
        window: &Window,
        cx: &App,
    ) -> Self {
        let theme = cx.theme();
        let scale = window.scale_factor().max(0.5);
        let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
        let shadow_insets = if show_shadows {
            PopupShadowInsets::for_depth(MENU_SHADOW_DEPTH, scale)
        } else {
            PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale,
            }
        };

        let (raw_w, natural_h, tiled, panel_app, corner_radius_dip, border_thickness_dip) =
            match model {
                MenuModel::Browser {
                    kind,
                    tree,
                    level,
                    expanded,
                    submenu_header,
                } => measure_browser_menu(
                    *kind,
                    tree,
                    *level,
                    *expanded,
                    *submenu_header,
                    window,
                    theme,
                ),
                MenuModel::Folder {
                    folder,
                    can_add_child,
                    spaces,
                    level,
                } => measure_folder_menu(folder, *can_add_child, spaces, *level, window, theme),
            };

        let natural_h = natural_h + plugin_height;
        let resolved_radius = f32::from(theme.resolve_radius(px(corner_radius_dip)));
        let panel = matches!(model, MenuModel::Browser { tree, .. } if tree.panel);
        let max_card_h = available_menu_max_height_dip(shadow_insets, panel, window, cx);
        let max_card_w = window.display(cx).map_or(raw_w, |display| {
            (f32::from(display.visible_bounds().size.width)
                - f32::from(shadow_insets.horizontal_dip()))
            .max(1.0)
        });
        let card_width_dip = raw_w.ceil().min(max_card_w.floor().max(1.0));
        // Reserve the physical pixel that contains the final fraction of a row.
        let natural_px = (natural_h.max(MENU_MIN_HEIGHT_DIP) * scale).ceil();
        let max_px = (max_card_h * scale).floor().max(1.0);
        let card_height_dip = natural_px.min(max_px) / scale;
        let scrolling = natural_px > max_px;

        let window_width_dip = card_width_dip + f32::from(shadow_insets.horizontal_dip());
        let window_height_dip = card_height_dip + f32::from(shadow_insets.vertical_dip());

        #[expect(
            clippy::cast_possible_truncation,
            reason = "scaled content card pixel dimensions fit i32"
        )]
        let backdrop_rect_px = PopupBackdropRectPx {
            x_px: shadow_insets.left_px.cast_signed(),
            y_px: shadow_insets.top_px.cast_signed(),
            width_px: ((card_width_dip * scale).round() as i32).max(1),
            height_px: ((card_height_dip * scale).round() as i32).max(1),
        };

        Self {
            card_width_dip,
            card_height_dip,
            natural_height_dip: natural_h,
            max_height_dip: max_card_h,
            scale,
            scrolling,
            corner_radius_dip: resolved_radius,
            border_thickness_dip,
            shadow_insets,
            show_shadows,
            tiled,
            panel_app,
            window_width_dip,
            window_height_dip,
            backdrop_rect_px,
        }
    }

    /// The same menu with rows that are `missing` taller than they were
    /// measured. None when the card has to stay as it is.
    #[must_use]
    pub(crate) fn grown_by(&self, missing: f32) -> Option<Self> {
        let natural = self.card_height_dip + missing;
        let natural_px = (natural * self.scale).ceil();
        let max_px = (self.max_height_dip * self.scale).floor().max(1.0);
        let height = natural_px.min(max_px) / self.scale;
        let scrolling = natural_px > max_px;
        if height <= self.card_height_dip && scrolling == self.scrolling {
            return None;
        }
        let mut grown = Self {
            card_height_dip: height,
            natural_height_dip: natural,
            scrolling,
            window_height_dip: height + f32::from(self.shadow_insets.vertical_dip()),
            ..*self
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a menu is at most as tall as the screen"
        )]
        {
            grown.backdrop_rect_px.height_px = ((height * self.scale).round() as i32).max(1);
        }
        Some(grown)
    }

    /// Builds GPUI `PopupOptions` matching KryptonUI's flyout / panel anchor
    /// rules (`menu_presenter.cpp:603-605`, `app_menu.cpp:1851-1857`).
    #[must_use]
    pub(crate) fn popup_options(
        &self,
        parent: gpui::AnyWindowHandle,
        parent_offset: (f32, f32),
        client: Rect,
        anchor_frame: Rect,
        rtl: bool,
        kind: Option<MenuKind>,
    ) -> PopupOptions {
        let (dx, dy) = parent_offset;
        let anchor_rect = Bounds::new(
            point(px(anchor_frame.x - dx), px(anchor_frame.y - dy)),
            size(
                px(anchor_frame.width.max(0.0)),
                px(anchor_frame.height.max(0.0)),
            ),
        );
        let left_in = self.shadow_insets.left_dip();
        let top_in = self.shadow_insets.top_dip();
        let right_in = self.shadow_insets.right_dip();
        let bottom_in = self.shadow_insets.bottom_dip();

        let is_point = anchor_frame.width <= 0.5 && anchor_frame.height <= 0.5;
        let is_app = matches!(kind, Some(MenuKind::App));

        let below_space = (client.bottom() - anchor_frame.bottom()).max(0.0);
        let above_space = (anchor_frame.y - client.y).max(0.0);
        let prefer_above =
            !is_point && below_space < self.card_height_dip && above_space > below_space;

        let right_aligned = if is_app {
            !rtl
        } else if is_point {
            rtl
        } else if rtl {
            anchor_frame.right() - self.card_width_dip >= client.x
                || anchor_frame.x + self.card_width_dip > client.right()
        } else {
            anchor_frame.x + self.card_width_dip > client.right()
                && anchor_frame.right() - self.card_width_dip >= client.x
        };

        let (anchor, gravity, offset) = match (is_point, right_aligned, prefer_above) {
            (true, false, _) => (
                PopupAnchor::TopLeft,
                PopupGravity::BottomRight,
                point(-left_in, -top_in),
            ),
            (true, true, _) => (
                PopupAnchor::TopRight,
                PopupGravity::BottomLeft,
                point(right_in, -top_in),
            ),
            (false, false, false) => (
                PopupAnchor::BottomLeft,
                PopupGravity::BottomRight,
                point(-left_in, -top_in),
            ),
            (false, true, false) => (
                PopupAnchor::BottomRight,
                PopupGravity::BottomLeft,
                point(right_in, -top_in),
            ),
            (false, false, true) => (
                PopupAnchor::TopLeft,
                PopupGravity::TopRight,
                point(-left_in, bottom_in),
            ),
            (false, true, true) => (
                PopupAnchor::TopRight,
                PopupGravity::TopLeft,
                point(right_in, bottom_in),
            ),
        };

        let mut adjustment = PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::SLIDE_Y
            | PopupConstraintAdjustment::FLIP_Y;
        if is_point || !is_app {
            adjustment |= PopupConstraintAdjustment::FLIP_X;
        }

        PopupOptions {
            parent,
            anchor_rect,
            anchor,
            gravity,
            offset,
            constraint_adjustment: adjustment,
            grab: true,
        }
    }

    /// Builds GPUI `PopupOptions` for a cascading child submenu anchored beside
    /// `row_bounds_in_parent` inside its parent menu popup window
    /// (`CascadingMenuHelper.h:121`, `CascadingMenuHelper.cpp:672-680, 1051-1133`).
    ///
    /// Opens to the right of the parent card edge in LTR (left in RTL) with
    /// WinUI's 4 DIP overlap, aligns the first row's top with the parent row's
    /// top, flips horizontally/vertically when the monitor work area lacks
    /// space, and slides to stay fully on screen.
    #[must_use]
    pub(crate) fn submenu_popup_options(
        &self,
        parent: gpui::AnyWindowHandle,
        parent_card_bounds: Bounds<Pixels>,
        row_bounds_in_parent: Bounds<Pixels>,
        rtl: bool,
        sizes: &LookSizes,
    ) -> PopupOptions {
        let left_in = self.shadow_insets.left_dip();
        let top_in = self.shadow_insets.top_dip();
        let right_in = self.shadow_insets.right_dip();
        let bottom_in = self.shadow_insets.bottom_dip();

        let card_pad = if self.panel_app {
            sizes.app_menu.app_frame_padding
        } else if self.tiled {
            SITE_DATA_MENU.gap
        } else {
            sizes.menu.padding
        };
        let first_row_inset_y = top_in + px(self.border_thickness_dip) + card_pad;
        // Compensate the asymmetric bottom-vs-top shadow inset on `anchor_rect.bottom`
        // so that if `FLIP_Y` aligns the child's bottom to `anchor_rect.bottom`, the
        // child's last row bottom aligns with `row_bounds_in_parent.bottom()`.
        let shadow_y_diff = bottom_in - top_in;
        let anchor_rect = Bounds::new(
            point(parent_card_bounds.origin.x, row_bounds_in_parent.origin.y),
            size(
                parent_card_bounds.size.width.max(px(1.0)),
                (row_bounds_in_parent.size.height + shadow_y_diff).max(px(1.0)),
            ),
        );

        let (anchor, gravity, offset_x) = if rtl {
            (
                PopupAnchor::TopLeft,
                PopupGravity::BottomLeft,
                right_in + SUBMENU_OVERLAP_DIP,
            )
        } else {
            (
                PopupAnchor::TopRight,
                PopupGravity::BottomRight,
                -(left_in + SUBMENU_OVERLAP_DIP),
            )
        };

        PopupOptions {
            parent,
            anchor_rect,
            anchor,
            gravity,
            offset: point(offset_x, -first_row_inset_y),
            constraint_adjustment: PopupConstraintAdjustment::FLIP_X
                | PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::FLIP_Y
                | PopupConstraintAdjustment::SLIDE_Y,
            grab: true,
        }
    }
}

/// A menu grows with its rows up to the height of the screen without the
/// taskbar, and scrolls beyond it. Panels stay a margin away from its edges
/// (`AppMenuPresenter::Reposition`, `PopupViewport(DisplayWorkArea(..))`).
fn available_menu_max_height_dip(
    insets: PopupShadowInsets,
    panel: bool,
    window: &Window,
    cx: &App,
) -> f32 {
    let Some(display) = window.display(cx) else {
        return UNKNOWN_SCREEN_HEIGHT_DIP;
    };
    let work_h = f32::from(display.visible_bounds().size.height);
    let monitor_cap = (work_h - f32::from(insets.vertical_dip())).max(MENU_MIN_HEIGHT_DIP);
    if panel {
        let margin = f32::from(cx.theme().spacing.window_margin).min(work_h / 2.0);
        return monitor_cap
            .min(work_h - 2.0 * margin)
            .max(MENU_MIN_HEIGHT_DIP);
    }
    monitor_cap
}

fn measure_text_width(text: &str, font: &Font, font_size: Pixels, window: &Window) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let runs = [TextRun {
        len: text.len(),
        font: font.clone(),
        color: gpui::transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), font_size, &runs, None);
    f32::from(line.width).ceil()
}

fn measure_browser_menu(
    kind: MenuKind,
    tree: &MenuTree,
    level: usize,
    expanded: bool,
    submenu_header: bool,
    window: &Window,
    theme: &Theme,
) -> (f32, f32, bool, bool, f32, f32) {
    let items = tree.menus.get(level).map_or(&[][..], Vec::as_slice);
    let root_items = tree.menus.first().map_or(&[][..], Vec::as_slice);
    let tiled = tree.panel
        && root_items
            .iter()
            .any(|item| item.kind == MenuItemType::Grid);
    let navigation_root = tree.panel
        && root_items
            .iter()
            .any(|item| item.kind == MenuItemType::Controls && item.label.is_empty());
    let panel_app = tree.panel && kind == MenuKind::App;
    let site_info = tree.panel && kind == MenuKind::Security;
    let translation = tree.panel && kind == MenuKind::Action;

    let corner_radius_dip = if tiled || (navigation_root && !panel_app) {
        f32::from(SITE_DATA_MENU.panel_radius)
    } else {
        f32::from(theme.sizes.menu.radius)
    };
    let border_thickness_dip = f32::from(round_layout(
        if tiled {
            SITE_DATA_MENU.border_width
        } else {
            theme.sizes.menu.border_width
        },
        window,
    ));

    if tree.panel {
        return measure_panel_menu(
            items,
            tree,
            PanelLayoutSpec {
                panel_app,
                site_info,
                translation,
                tiled,
                submenu_header,
                corner_radius_dip,
                border_thickness_dip,
            },
            window,
            theme,
        );
    }

    let metrics = theme.menu_metrics();
    let font_size = theme.scale_font(metrics.font_size);
    let font = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::NORMAL,
        ..Font::default()
    };
    let shortcut_font = Font {
        family: theme.typography.shortcut_family.clone(),
        ..font.clone()
    };

    let has_page_header = level == 0 && tree.page_context;
    let page_cells = if has_page_header {
        Some(page_menu_commands(tree))
    } else {
        None
    };

    let skip = |item: &MenuItem| -> bool {
        let Some(cells) = &page_cells else {
            return false;
        };
        item.is_visible()
            && item.kind == MenuItemType::Command
            && cells.iter().flatten().any(|cell| {
                cell.host_item
                    .is_some_and(|h| h.command_id == item.command_id)
            })
    };

    let mut visible_items = Vec::with_capacity(items.len());
    let compact = append_context_menu_rows(
        items,
        expanded || tree.full_context_menu,
        |item| visible_items.push(item),
        skip,
    );

    let reserve_icon = visible_items.iter().any(|item| {
        item.icon.is_some()
            || item.role_icon.is_some()
            || !item.glyph.is_empty()
            || item.kind == MenuItemType::Check
            || item.kind == MenuItemType::Radio
    });
    let has_trailing = visible_items.iter().any(|item| {
        item.kind == MenuItemType::Submenu
            || item.submenu.is_some()
            || item.kind == MenuItemType::Check
            || item.kind == MenuItemType::Radio
            || (item.kind == MenuItemType::Command && item.checked)
    });

    let pad = f32::from(theme.sizes.menu.padding);
    let row_inline_pad =
        2.0 * f32::from(metrics.row_padding_inline) + 2.0 * f32::from(metrics.row_margin_inline);
    let icon_w = if reserve_icon {
        f32::from(metrics.icon_size) + f32::from(metrics.icon_gap)
    } else {
        0.0
    };
    let trailing_w = if has_trailing {
        f32::from(metrics.icon_size)
            + f32::from(metrics.icon_gap.max(CONTEXT_MENU.submenu_arrow_gap))
    } else {
        0.0
    };

    let mut max_row_w = 0.0_f32;
    let row_h = f32::from(metrics.row_height(font_size) + 2.0 * metrics.row_margin_block);
    let sep_h =
        f32::from(round_layout(px(1.0), window)) + 2.0 * f32::from(metrics.separator_padding_block);
    let section_h =
        (f32::from(theme.scale_font(theme.typography.size_small)) * MENU_LINE_HEIGHT).round() + 8.0;

    let mut body_h = 0.0_f32;
    if submenu_header {
        body_h += row_h + sep_h;
        max_row_w = max_row_w.max(140.0);
    }
    if let Some(cells) = &page_cells {
        let cell_count = cells.iter().flatten().count();
        if cell_count > 0 {
            // Dividers overlay the cells; only the line below and its block
            // gap add height (`PageMenuHeader`).
            let cells_w = (cell_count as f32) * f32::from(CONTEXT_MENU.command_cell_min_width);
            max_row_w = max_row_w.max(cells_w.min(f32::from(CONTEXT_MENU.command_max_width)));
            body_h += f32::from(CONTEXT_MENU.command_cell_min_height)
                + f32::from(round_layout(CONTEXT_MENU.command_divider_width, window))
                + f32::from(CONTEXT_MENU.command_inset_block);
        }
    }

    for item in &visible_items {
        match item.kind {
            MenuItemType::Separator => body_h += sep_h,
            MenuItemType::Title => {
                body_h += section_h;
                let w = measure_text_width(&item.label, &font, font_size, window)
                    + 2.0 * f32::from(metrics.row_padding_inline);
                max_row_w = max_row_w.max(w);
            }
            MenuItemType::Command
            | MenuItemType::Check
            | MenuItemType::Radio
            | MenuItemType::Submenu
            | MenuItemType::Header
            | MenuItemType::Controls
            | MenuItemType::Grid
            | MenuItemType::Section
            | MenuItemType::Footer
            | MenuItemType::More => {
                body_h += row_h;
                let label_w = measure_text_width(&item.label, &font, font_size, window);
                let accel_w = if item.trailing_text().is_empty() {
                    0.0
                } else {
                    f32::from(CONTEXT_MENU.shortcut_leading_gap)
                        + measure_text_width(
                            item.trailing_text(),
                            &shortcut_font,
                            font_size,
                            window,
                        )
                        + f32::from(CONTEXT_MENU.shortcut_trailing_gap)
                };
                max_row_w = max_row_w.max(row_inline_pad + icon_w + label_w + accel_w + trailing_w);
            }
        }
    }

    if compact {
        body_h += row_h;
        let more_label = t!("menu-show-more-options");
        let more_w = measure_text_width(more_label.as_ref(), &font, font_size, window);
        max_row_w = max_row_w.max(row_inline_pad + icon_w + more_w);
    }

    let card_w = (max_row_w + 2.0 * pad + 2.0 * border_thickness_dip)
        .clamp(MENU_MIN_WIDTH_DIP, MENU_MAX_WIDTH_DIP);
    let card_h = body_h + 2.0 * pad + 2.0 * border_thickness_dip;
    (
        card_w,
        card_h,
        false,
        false,
        corner_radius_dip,
        border_thickness_dip,
    )
}

#[derive(Clone, Copy)]
struct PanelLayoutSpec {
    panel_app: bool,
    site_info: bool,
    translation: bool,
    tiled: bool,
    submenu_header: bool,
    corner_radius_dip: f32,
    border_thickness_dip: f32,
}

fn measure_wrapped_height(
    text: &str,
    font: &Font,
    font_size: Pixels,
    wrap_width: f32,
    line_height: f32,
    window: &Window,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let runs = [TextRun {
        len: text.len(),
        font: font.clone(),
        color: gpui::transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let width = (wrap_width > 0.0).then_some(px(wrap_width));
    match window
        .text_system()
        .shape_text(text.to_owned().into(), font_size, &runs, width, None)
    {
        Ok(paragraphs) => {
            let lines: usize = paragraphs
                .iter()
                .map(|line| line.wrap_boundaries.len() + 1)
                .sum();
            (lines.max(1) as f32) * line_height
        }
        Err(_) => line_height,
    }
}

fn measure_panel_menu(
    items: &[MenuItem],
    tree: &MenuTree,
    spec: PanelLayoutSpec,
    window: &Window,
    theme: &Theme,
) -> (f32, f32, bool, bool, f32, f32) {
    let PanelLayoutSpec {
        panel_app,
        site_info,
        translation,
        tiled,
        submenu_header,
        corner_radius_dip,
        border_thickness_dip,
    } = spec;
    let container_pad = if panel_app {
        f32::from(theme.sizes.app_menu.app_frame_padding)
    } else if tiled {
        f32::from(SITE_DATA_MENU.gap)
    } else {
        f32::from(theme.sizes.menu.padding)
    };

    let small_size = theme.scale_font(theme.typography.size_small);
    let title_size = theme.scale_font(theme.typography.size);
    // GPUI's TextStyle::line_height_in_pixels rounds each line before layout.
    let small_line_h = (f32::from(small_size) * MENU_LINE_HEIGHT).round();
    let title_line_h = (f32::from(title_size) * MENU_LINE_HEIGHT).round();
    let font = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::NORMAL,
        ..Font::default()
    };
    let semibold_font = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::SEMIBOLD,
        ..Font::default()
    };
    let shortcut_font = Font {
        family: theme.typography.shortcut_family.clone(),
        weight: FontWeight::NORMAL,
        ..Font::default()
    };
    let shortcut_size = theme.scale_font(theme.sizes.app_menu.shortcut_size);

    let icon_size = f32::from(APP_MENU.icon_size);
    let icon_gap = f32::from(theme.sizes.app_menu.icon_gap);
    let row_pad_in = f32::from(theme.sizes.app_menu.row_padding_inline);
    let row_pad_bl = f32::from(theme.sizes.app_menu.row_padding_block);
    let row_margin_in = f32::from(theme.sizes.app_menu.row_margin_inline);
    let row_margin_bl = f32::from(theme.sizes.app_menu.row_margin_block);
    let ctrl_pad_bl = f32::from(APP_MENU.control_padding_block);
    let app_min_h = if panel_app {
        f32::from(theme.sizes.app_menu.app_row_min_height)
    } else {
        0.0
    };
    let border_slot = 2.0_f32;
    let outline_border_slot = 2.0 * f32::from(TRANSLATION.border_width);
    let hairline = f32::from(round_layout(APP_MENU.separator_width, window));
    let sep_h = hairline + 2.0 * f32::from(theme.sizes.app_menu.separator_margin_block);
    let tile_h = f32::from(SITE_DATA_MENU.tile_height);
    let tile_gap = f32::from(SITE_DATA_MENU.gap);
    let section_gap = f32::from(SITE_DATA_MENU.section_gap);
    let section_pad = f32::from(SITE_DATA_MENU.section_padding);
    let status_icon_size = f32::from(SITE_DATA_MENU.status_icon_size);

    let site_header = site_info
        && !submenu_header
        && items
            .first()
            .is_some_and(|item| item.kind == MenuItemType::Title);

    // First pass: width (only needed for variable-width panels).
    let card_w = if site_info {
        f32::from(SITE_INFO_MENU_WIDTH)
    } else if translation {
        f32::from(TRANSLATION.panel_width)
    } else if tiled {
        f32::from(SITE_DATA_MENU.panel_width)
    } else {
        let mut max_w = 0.0_f32;
        for (idx, item) in items.iter().enumerate() {
            if (site_header && idx == 0) || !item.is_visible() {
                continue;
            }
            match item.kind {
                MenuItemType::Separator | MenuItemType::Grid | MenuItemType::Footer => {}
                MenuItemType::Header | MenuItemType::Controls => {
                    let count = item
                        .submenu
                        .and_then(|sub| tree.menus.get(sub))
                        .map_or(0, |rows| rows.iter().filter(|r| r.is_visible()).count());
                    if count > 0 {
                        let label_w = measure_text_width(&item.label, &font, small_size, window);
                        let ctrl_w = if item.label.is_empty() {
                            (count as f32) * f32::from(SITE_DATA_MENU.tile_width)
                        } else {
                            let trailing = if panel_app && count == 4 {
                                f32::from(APP_MENU.zoom_fullscreen_gap)
                                    + 2.0
                                        * f32::from(
                                            APP_MENU.zoom_reset_padding_inline
                                                - APP_MENU.control_padding_inline,
                                        )
                            } else {
                                0.0
                            };
                            label_w
                                + 2.0 * row_pad_in
                                + 2.0 * row_margin_in
                                + icon_size
                                + icon_gap
                                + (count as f32)
                                    * (border_slot
                                        + icon_size
                                        + 2.0 * f32::from(APP_MENU.control_padding_inline))
                                + trailing
                        };
                        max_w = max_w.max(ctrl_w);
                    }
                }
                MenuItemType::Section => {
                    let w = measure_text_width(&item.label, &semibold_font, small_size, window)
                        + if item.role_icon.is_some() {
                            icon_size + icon_gap
                        } else {
                            0.0
                        };
                    max_w = max_w.max(w);
                }
                MenuItemType::Title
                | MenuItemType::Command
                | MenuItemType::Check
                | MenuItemType::Radio
                | MenuItemType::Submenu
                | MenuItemType::More => {
                    let label_w = measure_text_width(&item.label, &font, small_size, window);
                    let accel_w = if item.trailing_text().is_empty() {
                        0.0
                    } else {
                        icon_gap
                            + measure_text_width(
                                item.trailing_text(),
                                &shortcut_font,
                                shortcut_size,
                                window,
                            )
                    };
                    let trailing_w = if item.checked || item.submenu.is_some() {
                        icon_gap + icon_size
                    } else {
                        0.0
                    };
                    let pad_w =
                        2.0 * row_pad_in + 2.0 * row_margin_in + border_slot + icon_size + icon_gap;
                    max_w = max_w.max(pad_w + label_w + accel_w + trailing_w);
                }
            }
        }
        max_w + 2.0 * container_pad + 2.0 * border_thickness_dip
    };

    let inner_w = (card_w - 2.0 * container_pad - 2.0 * border_thickness_dip).max(40.0);
    let mut body_h = 0.0_f32;

    if site_header && let Some(first) = items.first() {
        let title_w = (inner_w - 2.0 * row_pad_in - tile_gap - status_icon_size).max(40.0);
        let title_h = measure_wrapped_height(
            &first.label,
            &semibold_font,
            title_size,
            title_w,
            title_line_h,
            window,
        );
        body_h += status_icon_size.max(title_h) + sep_h;
    }

    if submenu_header {
        let back_h = (small_line_h.max(icon_size) + 2.0 * row_pad_bl + border_slot).max(app_min_h)
            + 2.0 * row_margin_bl;
        let sub_title_h = title_line_h + 2.0 * row_pad_bl;
        body_h += back_h + sub_title_h + sep_h;
    }

    let compact_btn_h =
        (small_line_h.max(icon_size) + 2.0 * ctrl_pad_bl + border_slot).max(app_min_h);

    for (idx, item) in items.iter().enumerate() {
        if (site_header && idx == 0) || !item.is_visible() {
            continue;
        }
        match item.kind {
            MenuItemType::Separator => body_h += sep_h,
            MenuItemType::Header | MenuItemType::Controls => {
                let controls = item
                    .submenu
                    .and_then(|sub| tree.menus.get(sub))
                    .map_or(&[][..], Vec::as_slice);
                let is_zoom = panel_app
                    && item.kind == MenuItemType::Controls
                    && controls.len() == 4
                    && controls.get(1).is_some_and(|ctrl| {
                        ctrl.keep_open
                            && ctrl
                                .metadata
                                .as_ref()
                                .is_some_and(|meta| meta.flags.has(MenuMetadataFlag::Dynamic))
                    });
                if is_zoom {
                    body_h += compact_btn_h;
                } else if item.label.is_empty() && item.submenu.is_some() {
                    if controls.iter().any(MenuItem::is_visible) {
                        body_h += tile_h;
                    }
                } else {
                    let secondary = item
                        .metadata
                        .as_ref()
                        .map_or("", |meta| meta.secondary_label.as_str());
                    let has_toggle = item.kind == MenuItemType::Controls
                        && !secondary.is_empty()
                        && controls
                            .first()
                            .is_some_and(|first| first.kind == MenuItemType::Check);
                    if has_toggle {
                        let text_w = (inner_w
                            - 2.0 * row_margin_in
                            - border_slot
                            - status_icon_size
                            - icon_gap)
                            .max(1.0);
                        let label_h = if panel_app {
                            small_line_h
                        } else {
                            measure_wrapped_height(
                                &item.label,
                                &font,
                                small_size,
                                text_w,
                                small_line_h,
                                window,
                            )
                        };
                        let detail_h = measure_wrapped_height(
                            secondary,
                            &font,
                            small_size,
                            text_w,
                            small_line_h,
                            window,
                        );
                        let row_h = ((label_h + detail_h).max(status_icon_size)
                            + 2.0 * section_pad
                            + border_slot)
                            .max(app_min_h);
                        body_h += row_h + 2.0 * row_margin_bl;
                    } else {
                        let heading_h = small_line_h.max(if item.role_icon.is_some() {
                            icon_size
                        } else {
                            0.0
                        });
                        let any_visible = controls.iter().any(MenuItem::is_visible);
                        let row_h = if any_visible {
                            compact_btn_h.max(heading_h)
                        } else {
                            heading_h
                        };
                        body_h += row_h + 2.0 * row_margin_bl;
                    }
                }
            }
            MenuItemType::Grid => {
                let count = item
                    .submenu
                    .and_then(|sub| tree.menus.get(sub))
                    .map_or(0, |rows| rows.iter().filter(|r| r.is_visible()).count());
                if count > 0 {
                    let cols = SITE_DATA_MENU.columns.max(1);
                    let rows = count.div_ceil(cols);
                    body_h += (rows as f32) * tile_h
                        + (rows.saturating_sub(1) as f32) * tile_gap
                        + section_pad;
                }
            }
            MenuItemType::Section => {
                // The heading wraps in what its actions leave of the row
                // (`render_section`).
                let actions = item
                    .submenu
                    .and_then(|sub| tree.menus.get(sub))
                    .map_or(&[][..], Vec::as_slice);
                let mut actions_w = 0.0_f32;
                for action in actions.iter().filter(|action| action.is_visible()) {
                    let icon = action.role_icon.is_some() || !action.glyph.is_empty();
                    let label_w = if icon && action.role_icon.is_none() {
                        0.0
                    } else {
                        measure_text_width(&action.label, &font, small_size, window)
                    };
                    let icon_w = match (icon, label_w > 0.0) {
                        (true, true) => icon_size + icon_gap,
                        (true, false) => icon_size,
                        (false, _) => 0.0,
                    };
                    let check_w = if action.checked {
                        icon_gap + icon_size
                    } else {
                        0.0
                    };
                    actions_w += 2.0 * section_pad + border_slot + icon_w + label_w + check_w;
                }
                let has_icon = item.role_icon.is_some();
                let title_w =
                    inner_w - actions_w - if has_icon { icon_size + icon_gap } else { 0.0 };
                let title_h = measure_wrapped_height(
                    &item.label,
                    &semibold_font,
                    small_size,
                    title_w.max(1.0),
                    small_line_h,
                    window,
                )
                .max(if has_icon { icon_size } else { 0.0 });
                let action_h = if actions_w > 0.0 {
                    (small_line_h.max(icon_size) + border_slot).max(app_min_h)
                } else {
                    0.0
                };
                body_h += section_gap + tile_gap + title_h.max(action_h);
            }
            MenuItemType::Footer => {
                if item.submenu.is_some() {
                    body_h += if translation {
                        section_gap + tile_h
                    } else {
                        section_gap + hairline + tile_gap + tile_h
                    };
                }
            }
            MenuItemType::Title
            | MenuItemType::Command
            | MenuItemType::Check
            | MenuItemType::Radio
            | MenuItemType::Submenu
            | MenuItemType::More => {
                if translation && item.kind == MenuItemType::Title && item.glyph.is_empty() {
                    let caption_w = (inner_w - 2.0 * row_margin_in).max(40.0);
                    let caption_h = measure_wrapped_height(
                        &item.label,
                        &font,
                        small_size,
                        caption_w,
                        small_line_h,
                        window,
                    );
                    body_h += f32::from(TRANSLATION.caption_gap_before)
                        + caption_h.max(if item.role_icon.is_some() {
                            icon_size
                        } else {
                            0.0
                        })
                        + f32::from(TRANSLATION.caption_gap_after);
                    continue;
                }

                let secondary = item
                    .metadata
                    .as_ref()
                    .map_or("", |meta| meta.secondary_label.as_str());
                let has_icon =
                    item.role_icon.is_some() || !item.glyph.is_empty() || item.icon.is_some();
                let status = item.kind != MenuItemType::Title && !secondary.is_empty();
                let callout = translation && item.kind == MenuItemType::Title && has_icon;
                let flush = translation && !has_icon;
                let is_submenu = item.kind == MenuItemType::Submenu && item.submenu.is_some();

                let pad_in = if callout {
                    f32::from(TRANSLATION.callout_padding)
                } else if status {
                    0.0
                } else {
                    row_pad_in
                };
                let pad_bl = if callout {
                    f32::from(TRANSLATION.callout_padding)
                } else if status {
                    section_pad
                } else {
                    row_pad_bl
                };
                let margin_in = if status { 0.0 } else { row_margin_in };
                let margin_bl = if callout {
                    f32::from(TRANSLATION.callout_gap)
                } else if status {
                    0.0
                } else {
                    row_margin_bl
                };
                let icon_col = if (site_info && item.kind == MenuItemType::Title) || flush {
                    0.0
                } else if status {
                    status_icon_size
                } else {
                    icon_size
                };
                let col_gap = if callout {
                    f32::from(TRANSLATION.callout_icon_gap)
                } else if flush {
                    0.0
                } else {
                    icon_gap
                };
                let b = if callout || (translation && is_submenu) {
                    outline_border_slot
                } else {
                    border_slot
                };
                let accel_w = if item.trailing_text().is_empty() {
                    0.0
                } else {
                    col_gap
                        + measure_text_width(
                            item.trailing_text(),
                            &shortcut_font,
                            shortcut_size,
                            window,
                        )
                };
                let trailing_w = if is_submenu || item.checked {
                    col_gap + icon_size
                } else {
                    0.0
                };
                let text_w = (inner_w
                    - 2.0 * margin_in
                    - 2.0 * pad_in
                    - b
                    - icon_col
                    - if icon_col > 0.0 { col_gap } else { 0.0 }
                    - accel_w
                    - trailing_w)
                    .max(1.0);

                let label_h = if panel_app {
                    small_line_h
                } else {
                    measure_wrapped_height(
                        &item.label,
                        if callout { &semibold_font } else { &font },
                        small_size,
                        text_w,
                        small_line_h,
                        window,
                    )
                };
                let detail_h = if secondary.is_empty() {
                    0.0
                } else {
                    (if callout {
                        f32::from(TRANSLATION.callout_detail_gap)
                    } else {
                        0.0
                    }) + measure_wrapped_height(
                        secondary,
                        &font,
                        small_size,
                        text_w,
                        small_line_h,
                        window,
                    )
                };
                let icon_h = if status {
                    status_icon_size
                } else if icon_col > 0.0 {
                    icon_size
                } else {
                    0.0
                };
                let content_h = (label_h + detail_h).max(icon_h);
                body_h += (content_h + 2.0 * pad_bl + b).max(app_min_h) + 2.0 * margin_bl;
            }
        }
    }

    let card_h = body_h + 2.0 * container_pad + 2.0 * border_thickness_dip;
    (
        card_w,
        card_h,
        tiled,
        panel_app,
        corner_radius_dip,
        border_thickness_dip,
    )
}

fn measure_folder_menu(
    folder: &Folder,
    can_add_child: bool,
    spaces: &[Space],
    level: FolderMenuLevel,
    window: &Window,
    theme: &Theme,
) -> (f32, f32, bool, bool, f32, f32) {
    let metrics = theme.menu_metrics();
    let font_size = theme.scale_font(metrics.font_size);
    let font = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::NORMAL,
        ..Font::default()
    };
    let pad = f32::from(theme.sizes.menu.padding);
    let border = f32::from(round_layout(theme.sizes.menu.border_width, window));
    let row_inline_pad =
        2.0 * f32::from(metrics.row_padding_inline) + 2.0 * f32::from(metrics.row_margin_inline);
    let icon_w = f32::from(metrics.icon_size) + f32::from(metrics.icon_gap);
    let trailing_w = f32::from(metrics.icon_size) + f32::from(CONTEXT_MENU.submenu_arrow_gap);
    let row_h = f32::from(metrics.row_height(font_size) + 2.0 * metrics.row_margin_block);
    let sep_h =
        f32::from(round_layout(px(1.0), window)) + 2.0 * f32::from(metrics.separator_padding_block);

    let items = present_folder_menu(folder, can_add_child);
    let mut rows_count = 0_usize;
    let mut seps_count = 0_usize;
    let mut max_row_w = 0.0_f32;

    let mut measure_label = |label: &str| {
        let w = measure_text_width(label, &font, font_size, window);
        max_row_w = max_row_w.max(row_inline_pad + icon_w + w + trailing_w);
    };

    match level {
        FolderMenuLevel::Root => {
            for item in &items {
                if item.section
                    != kr_core::presentation::menus::folder_menu::FolderMenuSection::Main
                {
                    continue;
                }
                if item.separator {
                    seps_count += 1;
                }
                rows_count += 1;
                measure_label(kr_i18n::text(item.label.fluent_id()).as_ref());
                if item.command == kr_core::model::folder::FolderCommandKind::Rename {
                    rows_count += 1;
                    measure_label(t!("folders-change-icon").as_ref());
                }
            }
            // Submenu triggers: Live Folder + Move
            rows_count += 2;
            measure_label(t!("folders-live-folder-menu").as_ref());
            measure_label(t!("folders-move-folder-menu").as_ref());
        }
        FolderMenuLevel::Live | FolderMenuLevel::LiveInterval | FolderMenuLevel::LiveFilter => {
            for row in super::live_options::live_menu_rows(folder, level) {
                rows_count += 1;
                measure_label(row.label.as_ref());
            }
            for item in items.iter().filter(|_| level == FolderMenuLevel::Live) {
                if item.section
                    != kr_core::presentation::menus::folder_menu::FolderMenuSection::Live
                {
                    continue;
                }
                if item.separator {
                    seps_count += 1;
                }
                rows_count += 1;
                measure_label(kr_i18n::text(item.label.fluent_id()).as_ref());
            }
        }
        FolderMenuLevel::Move => {
            for item in &items {
                if item.section
                    != kr_core::presentation::menus::folder_menu::FolderMenuSection::Move
                {
                    continue;
                }
                rows_count += 1;
                measure_label(kr_i18n::text(item.label.fluent_id()).as_ref());
            }
        }
        FolderMenuLevel::MoveWorkspaces => {
            rows_count += spaces.len();
            for space in spaces {
                measure_label(&space.name);
            }
        }
    }

    let card_w =
        (max_row_w + 2.0 * pad + 2.0 * border).clamp(MENU_MIN_WIDTH_DIP, MENU_MAX_WIDTH_DIP);
    let card_h =
        (rows_count as f32) * row_h + (seps_count as f32) * sep_h + 2.0 * pad + 2.0 * border;
    (
        card_w,
        card_h,
        false,
        false,
        f32::from(theme.sizes.menu.radius),
        border,
    )
}

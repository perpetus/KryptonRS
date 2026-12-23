//! Stateless menu row, page-command header, and folder-menu element builders
//! (`menu_presenter.cpp`, `tab_list_folders.cpp`). Panel menus live in
//! `super::panel`.

use std::{cell::RefCell, rc::Rc};

use gpui::prelude::*;
use gpui::{AnyElement, App, Bounds, Pixels, SharedString, Window, canvas, div};
use kr_core::{
    core::ids::{ActionId, FolderId, SpaceId},
    model::ui_text::folders::FoldersText,
    model::{
        folder::{Folder, FolderCommandKind, LiveFolderProvider},
        menu::{MenuIcon, MenuItem, MenuItemType, MenuTree},
        navigation::NavCommand,
        space::Space,
    },
    presentation::menus::{
        context_rows::append_context_menu_rows,
        folder_menu::{FolderMenuLabel, FolderMenuSection, present_folder_menu},
        icons::folder_menu_icon,
        page_commands::page_menu_commands,
    },
    state::image_store::ImageStore,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, MenuRow, MenuSectionHeader,
    MenuSeparator,
    layout_rounding::round_layout,
    tokens::menus::{APP_MENU, CONTEXT_MENU, MenuDensity},
};

use crate::chrome::{backdrop::core_color_to_rgba, image_cache::StoreImageCache};

use super::{cascade::SubmenuTarget, geometry::FolderMenuLevel};

/// Shared per-view map of rendered row bounds in popup-window client DIPs.
pub(crate) type RowBoundsMap = Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>;

/// Per-render selection, open-submenu highlight, and bounds sink for cascading
/// flyout menus.
pub(crate) struct FlyoutRenderState<'a> {
    pub(crate) selected_row: Option<usize>,
    pub(crate) open_submenu_row: Option<usize>,
    pub(crate) row_bounds: &'a RowBoundsMap,
}

/// Interactive row descriptor used by keyboard navigation in cascading flyouts.
pub(crate) struct MenuInteractiveRow {
    pub(crate) row_idx: usize,
    pub(crate) enabled: bool,
    pub(crate) submenu: Option<SubmenuTarget>,
    pub(crate) activate: MenuRowAction,
}

/// Menu interaction events forwarded to [`super::view::MenuPopupView`].
#[derive(Clone)]
pub(crate) enum MenuRowAction {
    Command {
        command_id: i32,
        keep_open: bool,
    },
    /// Closes the active popup (for example, the site-information header close button).
    Dismiss,
    /// Invokes the first enabled command of a reorderable extension tile's
    /// *current* submenu, resolved live against the active `MenuTree`.
    ReorderableTileCommand {
        menu: usize,
        action_id: ActionId,
    },
    /// Navigates into a reorderable extension tile's *current* submenu,
    /// resolved live against the active `MenuTree`.
    ReorderableTileSubmenu {
        menu: usize,
        action_id: ActionId,
    },
    NavCommand(NavCommand),
    ExpandMore,
    /// In-place drill-down used strictly by panel menus (`tree.panel == true`).
    NavigateSubmenu {
        level: usize,
        title: SharedString,
    },
    NavigateBack,
    /// Immediate cascading submenu open (click / Enter / Right on a flyout row).
    OpenSubmenu {
        row_idx: usize,
        target: SubmenuTarget,
    },
    /// Pointer enter/leave on a cascading flyout row.
    HoverRow {
        row_idx: usize,
        target: Option<SubmenuTarget>,
        hovered: bool,
    },
    ChangeFolderIcon(FolderId),
    LiveFolderOption(FolderId, super::live_options::LiveOption),
    LiveFolderSignIn(FolderId),
    FolderCommand {
        folder: FolderId,
        kind: FolderCommandKind,
        space: Option<SpaceId>,
        live_provider: Option<LiveFolderProvider>,
    },
}

pub(crate) type ActionCallback = Rc<dyn Fn(MenuRowAction, &mut Window, &mut App)>;

pub(super) fn wrap_measured_row(
    row_idx: usize,
    row_bounds: &RowBoundsMap,
    row: AnyElement,
) -> AnyElement {
    let bounds_sink = Rc::clone(row_bounds);
    div()
        .relative()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    let mut map = bounds_sink.borrow_mut();
                    if row_idx >= map.len() {
                        map.resize(row_idx + 1, None);
                    }
                    if let Some(slot) = map.get_mut(row_idx) {
                        *slot = Some(bounds);
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(row)
        .into_any_element()
}

pub(super) fn map_icon_role(icon: Option<MenuIcon>) -> Option<Icon> {
    let icon = icon?;
    IconRole::from_name(icon.role.0).map(Icon::Role)
}

/// The live folder rows show their source's logo, which no icon pack carries.
fn source_logo(icon: Option<MenuIcon>) -> Option<&'static str> {
    match icon?.role.0 {
        "logo_github" => {
            crate::session::live_folder::provider_icon(LiveFolderProvider::PullRequests)
        }
        "logo_rss" => crate::session::live_folder::provider_icon(LiveFolderProvider::Rss),
        _ => None,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared builder handles both panel rows and cascading flyout rows"
)]
fn build_menu_row(
    id: impl Into<gpui::ElementId>,
    item: &MenuItem,
    reserve_icon_slot: bool,
    density_override: Option<MenuDensity>,
    cascading_row: Option<(usize, bool, bool)>,
    image_store: &ImageStore,
    image_cache: &mut StoreImageCache,
    on_action: &ActionCallback,
) -> MenuRow {
    let label = SharedString::from(item.label.clone());
    let enabled = item.enabled && item.kind != MenuItemType::Title;
    let mut row = MenuRow::new(id, label)
        .enabled(enabled)
        .reserve_icon_slot(reserve_icon_slot);

    if let Some(density) = density_override {
        row = row.density(density);
    }

    if let Some((_, selected, _)) = cascading_row {
        row = row.selected(selected);
    }

    if let Some(bitmap) = item
        .icon
        .and_then(|image_id| image_cache.resolve(image_id, image_store))
    {
        row = row.bitmap(bitmap);
    } else if let Some(logo) = source_logo(item.role_icon) {
        row = row.svg_asset(logo);
    } else if let Some(role_icon) = map_icon_role(item.role_icon) {
        row = row.icon(role_icon);
    } else if !item.glyph.is_empty() {
        let color = item.glyph_color.map(core_color_to_rgba);
        row = row.glyph(SharedString::from(item.glyph.clone()), color);
    }

    if !item.trailing_text().is_empty() {
        row = row.shortcut(SharedString::from(item.trailing_text().to_owned()));
    }

    let submenu_open = cascading_row.is_some_and(|(_, _, open)| open);
    if item.submenu.is_some() || item.kind == MenuItemType::Submenu {
        row = row.submenu(submenu_open);
    } else if item.kind == MenuItemType::Check
        || item.kind == MenuItemType::Radio
        || (item.kind == MenuItemType::Command && item.checked)
    {
        row = row.toggle(item.checked);
    }

    let command_id = item.command_id;
    let keep_open = item.keep_open;
    let submenu = item.submenu;
    let is_more = item.kind == MenuItemType::More;
    let nav_title = SharedString::from(item.label.clone());

    if let Some((row_idx, _, _)) = cascading_row {
        let hover_target = (enabled)
            .then_some(submenu)
            .flatten()
            .map(|level| SubmenuTarget::Browser { level });
        let on_hover_action = Rc::clone(on_action);
        row = row.on_hover(move |&hovered, window, cx| {
            on_hover_action(
                MenuRowAction::HoverRow {
                    row_idx,
                    target: hover_target,
                    hovered,
                },
                window,
                cx,
            );
        });
    }

    let on_action = Rc::clone(on_action);
    row.on_click(move |_, window, cx| {
        if is_more {
            on_action(MenuRowAction::ExpandMore, window, cx);
        } else if let Some(level) = submenu {
            if let Some((row_idx, _, _)) = cascading_row {
                on_action(
                    MenuRowAction::OpenSubmenu {
                        row_idx,
                        target: SubmenuTarget::Browser { level },
                    },
                    window,
                    cx,
                );
            } else {
                on_action(
                    MenuRowAction::NavigateSubmenu {
                        level,
                        title: nav_title.clone(),
                    },
                    window,
                    cx,
                );
            }
        } else {
            on_action(
                MenuRowAction::Command {
                    command_id,
                    keep_open,
                },
                window,
                cx,
            );
        }
    })
}

/// Collects the interactive rows of a cascading browser flyout level in display
/// order so keyboard navigation matches rendered row indices exactly.
#[must_use]
pub(crate) fn collect_flyout_interactive_rows(
    tree: &MenuTree,
    level: usize,
    expanded: bool,
) -> Vec<MenuInteractiveRow> {
    let items = tree.menus.get(level).map_or(&[][..], Vec::as_slice);
    let page_cells = (level == 0 && tree.page_context).then(|| page_menu_commands(tree));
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

    let mut visible = Vec::with_capacity(items.len());
    let compact = append_context_menu_rows(
        items,
        expanded || tree.full_context_menu,
        |item| visible.push(item),
        skip,
    );

    let mut rows = Vec::with_capacity(visible.len() + 1);
    let mut row_idx = 0_usize;
    for item in visible {
        match item.kind {
            MenuItemType::Separator | MenuItemType::Title => {}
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
                let submenu = item
                    .submenu
                    .map(|lvl| SubmenuTarget::Browser { level: lvl });
                let activate = if item.kind == MenuItemType::More {
                    MenuRowAction::ExpandMore
                } else if let Some(target) = submenu {
                    MenuRowAction::OpenSubmenu { row_idx, target }
                } else {
                    MenuRowAction::Command {
                        command_id: item.command_id,
                        keep_open: item.keep_open,
                    }
                };
                rows.push(MenuInteractiveRow {
                    row_idx,
                    enabled: item.enabled,
                    submenu,
                    activate,
                });
                row_idx += 1;
            }
        }
    }
    if compact {
        rows.push(MenuInteractiveRow {
            row_idx,
            enabled: true,
            submenu: None,
            activate: MenuRowAction::ExpandMore,
        });
    }
    rows
}

/// Renders a standard `MenuFlyout` level (`tree.panel == false`).
#[expect(
    clippy::too_many_arguments,
    reason = "Flyout rendering combines tree level, cascade highlight state, image store, and action callback"
)]
pub(crate) fn render_flyout_items(
    tree: &MenuTree,
    level: usize,
    expanded: bool,
    flyout: &FlyoutRenderState<'_>,
    image_store: &ImageStore,
    image_cache: &mut StoreImageCache,
    on_action: &ActionCallback,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let items = tree.menus.get(level).map_or(&[][..], Vec::as_slice);
    let theme = cx.theme();
    let mut out = Vec::with_capacity(items.len() + 3);

    let page_cells = (level == 0 && tree.page_context).then(|| page_menu_commands(tree));
    if let Some(cells) = &page_cells {
        let active_cells: Vec<_> = cells.iter().flatten().collect();
        if !active_cells.is_empty() {
            // `PageMenuHeader`: equal cells across the presenter, each divider
            // overlaid on its cell's leading edge, then a 1 DIP menu-border
            // line inset inline and a block gap before the first row.
            let on_strip_hover = Rc::clone(on_action);
            let mut strip = div()
                .id("menu-page-cmd-strip")
                .w_full()
                .flex()
                .flex_row()
                .on_hover(move |&hovered, window, cx| {
                    on_strip_hover(
                        MenuRowAction::HoverRow {
                            row_idx: usize::MAX,
                            target: None,
                            hovered,
                        },
                        window,
                        cx,
                    );
                });
            for (idx, cell) in active_cells.into_iter().enumerate() {
                let label = kr_i18n::text(cell.label.fluent_id());
                let icon = map_icon_role(Some(cell.icon)).unwrap_or(Icon::Role(IconRole::More));
                let enabled = cell.enabled;
                let ink = if enabled {
                    theme.palette.text
                } else {
                    theme.palette.menu_disabled
                };
                let hover = theme.palette.button_hover;
                let pressed = theme.palette.button_pressed;
                let radius = theme.resolve_radius(APP_MENU.row_radius);
                let host_cmd = cell.host_item.map(|item| (item.command_id, item.keep_open));
                let nav_cmd = cell.navigation;
                let on_action = Rc::clone(on_action);

                strip = strip.child(
                    div()
                        .id(("page-cmd-cell", idx))
                        .role(gpui::Role::MenuItem)
                        .aria_label(label.clone())
                        .relative()
                        .flex_1()
                        .min_w(CONTEXT_MENU.command_cell_min_width)
                        .min_h(CONTEXT_MENU.command_cell_min_height)
                        .px(CONTEXT_MENU.command_cell_padding_inline)
                        .py(CONTEXT_MENU.command_cell_padding_block)
                        .rounded(radius)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(CONTEXT_MENU.command_icon_gap)
                        .when(enabled, |el| {
                            el.hover(move |s| s.bg(hover))
                                .active(move |s| s.bg(pressed))
                                .on_click(move |_, window, cx| {
                                    if let Some((command_id, keep_open)) = host_cmd {
                                        on_action(
                                            MenuRowAction::Command {
                                                command_id,
                                                keep_open,
                                            },
                                            window,
                                            cx,
                                        );
                                    } else if let Some(cmd) = nav_cmd {
                                        on_action(MenuRowAction::NavCommand(cmd), window, cx);
                                    }
                                })
                        })
                        .child(
                            IconView::new(icon)
                                .size(CONTEXT_MENU.command_icon_size)
                                .color(ink)
                                .surface(IconSurface::Menu)
                                .enabled(enabled),
                        )
                        .child(
                            div()
                                .max_w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_family(theme.typography.family.clone())
                                .text_size(theme.scale_font(CONTEXT_MENU.command_font_size))
                                .text_color(ink)
                                .child(label),
                        )
                        .when(idx > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .bottom_0()
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(round_layout(
                                                CONTEXT_MENU.command_divider_width,
                                                window,
                                            ))
                                            .h(CONTEXT_MENU.command_divider_height)
                                            .bg(theme.menu.border),
                                    ),
                            )
                        }),
                );
            }
            out.push(strip.into_any_element());
            out.push(
                div()
                    .flex_none()
                    .h(round_layout(CONTEXT_MENU.command_divider_width, window))
                    .mx(CONTEXT_MENU.command_inset_inline)
                    .mb(CONTEXT_MENU.command_inset_block)
                    .bg(theme.menu.border)
                    .into_any_element(),
            );
        }
    }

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

    let mut visible = Vec::with_capacity(items.len());
    let compact = append_context_menu_rows(
        items,
        expanded || tree.full_context_menu,
        |item| visible.push(item),
        skip,
    );

    let reserve_icon = visible.iter().any(|item| {
        item.icon.is_some()
            || item.role_icon.is_some()
            || !item.glyph.is_empty()
            || item.kind == MenuItemType::Check
            || item.kind == MenuItemType::Radio
    });

    let mut row_idx = 0_usize;
    for (idx, item) in visible.into_iter().enumerate() {
        match item.kind {
            MenuItemType::Separator => out.push(MenuSeparator::new().into_any_element()),
            MenuItemType::Title => out.push(
                MenuSectionHeader::new(SharedString::from(item.label.clone())).into_any_element(),
            ),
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
                let selected = flyout.selected_row == Some(row_idx);
                let submenu_open = flyout.open_submenu_row == Some(row_idx);
                let row = build_menu_row(
                    ("menu-row", (level << 16) | idx),
                    item,
                    reserve_icon,
                    None,
                    Some((row_idx, selected, submenu_open)),
                    image_store,
                    image_cache,
                    on_action,
                )
                .into_any_element();
                out.push(wrap_measured_row(row_idx, flyout.row_bounds, row));
                row_idx += 1;
            }
        }
    }

    if compact {
        let selected = flyout.selected_row == Some(row_idx);
        let on_click_action = Rc::clone(on_action);
        let on_hover_action = Rc::clone(on_action);
        let row = MenuRow::new(("menu-more", level), t!("menu-show-more-options"))
            .reserve_icon_slot(reserve_icon)
            .selected(selected)
            .on_hover(move |&hovered, window, cx| {
                on_hover_action(
                    MenuRowAction::HoverRow {
                        row_idx,
                        target: None,
                        hovered,
                    },
                    window,
                    cx,
                );
            })
            .on_click(move |_, window, cx| {
                on_click_action(MenuRowAction::ExpandMore, window, cx);
            })
            .into_any_element();
        out.push(wrap_measured_row(row_idx, flyout.row_bounds, row));
    }

    out
}

/// Collects interactive rows for a local sidebar folder menu level in display
/// order so keyboard navigation matches rendered row indices.
#[must_use]
pub(crate) fn collect_folder_interactive_rows(
    folder: &Folder,
    can_add_child: bool,
    spaces: &[Space],
    level: FolderMenuLevel,
) -> Vec<MenuInteractiveRow> {
    let items = present_folder_menu(folder, can_add_child);
    let folder_id = folder.id;
    let mut rows = Vec::with_capacity(items.len() + 2);
    let mut row_idx = 0_usize;

    match level {
        FolderMenuLevel::Root => {
            let mut grouped = false;
            for item in &items {
                if item.section != FolderMenuSection::Main && !grouped {
                    grouped = true;
                    rows.push(MenuInteractiveRow {
                        row_idx,
                        enabled: folder.live_supported,
                        submenu: Some(SubmenuTarget::Folder(FolderMenuLevel::Live)),
                        activate: MenuRowAction::OpenSubmenu {
                            row_idx,
                            target: SubmenuTarget::Folder(FolderMenuLevel::Live),
                        },
                    });
                    row_idx += 1;
                    rows.push(MenuInteractiveRow {
                        row_idx,
                        enabled: true,
                        submenu: Some(SubmenuTarget::Folder(FolderMenuLevel::Move)),
                        activate: MenuRowAction::OpenSubmenu {
                            row_idx,
                            target: SubmenuTarget::Folder(FolderMenuLevel::Move),
                        },
                    });
                    row_idx += 1;
                }
                if item.section != FolderMenuSection::Main {
                    continue;
                }
                rows.push(MenuInteractiveRow {
                    row_idx,
                    enabled: item.enabled,
                    submenu: None,
                    activate: MenuRowAction::FolderCommand {
                        folder: folder_id,
                        kind: item.command,
                        space: None,
                        live_provider: item.live_provider,
                    },
                });
                row_idx += 1;
                if item.command == FolderCommandKind::Rename {
                    rows.push(MenuInteractiveRow {
                        row_idx,
                        enabled: true,
                        submenu: None,
                        activate: MenuRowAction::ChangeFolderIcon(folder_id),
                    });
                    row_idx += 1;
                }
            }
        }
        FolderMenuLevel::Live | FolderMenuLevel::LiveInterval | FolderMenuLevel::LiveFilter => {
            for row in super::live_options::live_menu_rows(folder, level) {
                use super::live_options::LiveMenuContent;
                let submenu = if let LiveMenuContent::Submenu(level) = row.content {
                    Some(SubmenuTarget::Folder(level))
                } else {
                    None
                };
                let action = row.content.action(folder).or_else(|| {
                    submenu.map(|target| MenuRowAction::OpenSubmenu { row_idx, target })
                });
                rows.push(MenuInteractiveRow {
                    row_idx,
                    submenu,
                    enabled: action.is_some(),
                    activate: action.unwrap_or(MenuRowAction::Dismiss),
                });
                row_idx += 1;
            }
            for item in items.iter().filter(|_| level == FolderMenuLevel::Live) {
                if item.section != FolderMenuSection::Live {
                    continue;
                }
                rows.push(MenuInteractiveRow {
                    row_idx,
                    enabled: item.enabled,
                    submenu: None,
                    activate: MenuRowAction::FolderCommand {
                        folder: folder_id,
                        kind: item.command,
                        space: None,
                        live_provider: item.live_provider,
                    },
                });
                row_idx += 1;
            }
        }
        FolderMenuLevel::Move => {
            for item in &items {
                if item.section != FolderMenuSection::Move {
                    continue;
                }
                if item.workspaces {
                    let target = SubmenuTarget::Folder(FolderMenuLevel::MoveWorkspaces);
                    rows.push(MenuInteractiveRow {
                        row_idx,
                        enabled: !spaces.is_empty(),
                        submenu: Some(target),
                        activate: MenuRowAction::OpenSubmenu { row_idx, target },
                    });
                } else {
                    rows.push(MenuInteractiveRow {
                        row_idx,
                        enabled: item.enabled,
                        submenu: None,
                        activate: MenuRowAction::FolderCommand {
                            folder: folder_id,
                            kind: item.command,
                            space: None,
                            live_provider: None,
                        },
                    });
                }
                row_idx += 1;
            }
        }
        FolderMenuLevel::MoveWorkspaces => {
            for space in spaces {
                let Some(space_id) = space.id else {
                    continue;
                };
                rows.push(MenuInteractiveRow {
                    row_idx,
                    enabled: true,
                    submenu: None,
                    activate: MenuRowAction::FolderCommand {
                        folder: folder_id,
                        kind: FolderCommandKind::Move,
                        space: Some(space_id),
                        live_provider: None,
                    },
                });
                row_idx += 1;
            }
        }
    }

    rows
}

/// Renders the local sidebar folder context menu (`tab_list_folders.cpp:239-444`).
pub(crate) fn render_folder_menu_items(
    folder: &Folder,
    can_add_child: bool,
    spaces: &[Space],
    level: FolderMenuLevel,
    flyout: &FlyoutRenderState<'_>,
    on_action: &ActionCallback,
    _cx: &App,
) -> Vec<AnyElement> {
    let items = present_folder_menu(folder, can_add_child);
    let folder_id = folder.id;
    let mut out = Vec::with_capacity(items.len() + 4);
    let mut row_idx = 0_usize;

    let push_folder_leaf = |out: &mut Vec<AnyElement>,
                            row_idx: &mut usize,
                            id: (&'static str, usize),
                            label: SharedString,
                            enabled: bool,
                            action: MenuRowAction,
                            icon: Option<Icon>| {
        let current_idx = *row_idx;
        *row_idx += 1;
        let on_click_action = Rc::clone(on_action);
        let on_hover_action = Rc::clone(on_action);
        let provider = if let MenuRowAction::FolderCommand { live_provider, .. } = &action {
            *live_provider
        } else {
            None
        };
        let checked = if let MenuRowAction::LiveFolderOption(_, option) = &action {
            Some(match *option {
                super::live_options::LiveOption::Interval(minutes) => {
                    minutes == folder.live_interval_minutes
                }
                super::live_options::LiveOption::Filter(source) => source == folder.live_source,
            })
        } else {
            None
        };
        let mut row = MenuRow::new(id, label)
            .enabled(enabled)
            .selected(flyout.selected_row == Some(current_idx))
            .reserve_icon_slot(true)
            .when_some(checked, MenuRow::toggle)
            .on_hover(move |&hovered, window, cx| {
                on_hover_action(
                    MenuRowAction::HoverRow {
                        row_idx: current_idx,
                        target: None,
                        hovered,
                    },
                    window,
                    cx,
                );
            });
        if let Some(path) = provider.and_then(crate::session::live_folder::provider_icon) {
            row = row.svg_asset(path);
        } else if let Some(ic) = icon {
            row = row.icon(ic);
        }
        let el = row
            .on_click(move |_, window, cx| {
                on_click_action(action.clone(), window, cx);
            })
            .into_any_element();
        out.push(wrap_measured_row(current_idx, flyout.row_bounds, el));
    };

    let push_folder_submenu = |out: &mut Vec<AnyElement>,
                               row_idx: &mut usize,
                               id: &'static str,
                               label: SharedString,
                               enabled: bool,
                               icon: Option<Icon>,
                               target_level: FolderMenuLevel| {
        let current_idx = *row_idx;
        *row_idx += 1;
        let target = SubmenuTarget::Folder(target_level);
        let hover_target = enabled.then_some(target);
        let on_click_action = Rc::clone(on_action);
        let on_hover_action = Rc::clone(on_action);
        let mut row = MenuRow::new(id, label)
            .enabled(enabled)
            .selected(flyout.selected_row == Some(current_idx))
            .reserve_icon_slot(true)
            .submenu(flyout.open_submenu_row == Some(current_idx))
            .on_hover(move |&hovered, window, cx| {
                on_hover_action(
                    MenuRowAction::HoverRow {
                        row_idx: current_idx,
                        target: hover_target,
                        hovered,
                    },
                    window,
                    cx,
                );
            });
        if target_level == FolderMenuLevel::Live
            && let Some(path) = crate::session::live_folder::provider_icon(
                if folder.live_kind == LiveFolderProvider::Off {
                    LiveFolderProvider::Rss
                } else {
                    folder.live_kind
                },
            )
        {
            row = row.svg_asset(path);
        } else if let Some(ic) = icon {
            row = row.icon(ic);
        }
        let el = row
            .on_click(move |_, window, cx| {
                on_click_action(
                    MenuRowAction::OpenSubmenu {
                        row_idx: current_idx,
                        target,
                    },
                    window,
                    cx,
                );
            })
            .into_any_element();
        out.push(wrap_measured_row(current_idx, flyout.row_bounds, el));
    };

    match level {
        FolderMenuLevel::Root => {
            let mut grouped = false;
            for (idx, item) in items.iter().enumerate() {
                if item.section != FolderMenuSection::Main && !grouped {
                    grouped = true;
                    push_folder_submenu(
                        &mut out,
                        &mut row_idx,
                        "folder-live-submenu",
                        t!("folders-live-folder-menu"),
                        folder.live_supported,
                        map_icon_role(folder_menu_icon(FolderMenuLabel::Folder(
                            FoldersText::LiveFolderMenu,
                        ))),
                        FolderMenuLevel::Live,
                    );
                    push_folder_submenu(
                        &mut out,
                        &mut row_idx,
                        "folder-move-submenu",
                        t!("folders-move-folder-menu"),
                        true,
                        map_icon_role(folder_menu_icon(FolderMenuLabel::Folder(
                            FoldersText::MoveFolderMenu,
                        ))),
                        FolderMenuLevel::Move,
                    );
                }
                if item.section != FolderMenuSection::Main {
                    continue;
                }
                if item.separator {
                    out.push(MenuSeparator::new().into_any_element());
                }
                let icon = map_icon_role(folder_menu_icon(item.label));
                push_folder_leaf(
                    &mut out,
                    &mut row_idx,
                    ("folder-main", idx),
                    kr_i18n::text(item.label.fluent_id()),
                    item.enabled,
                    MenuRowAction::FolderCommand {
                        folder: folder_id,
                        kind: item.command,
                        space: None,
                        live_provider: item.live_provider,
                    },
                    icon,
                );
                if item.command == FolderCommandKind::Rename {
                    push_folder_leaf(
                        &mut out,
                        &mut row_idx,
                        ("folder-change-icon", idx),
                        t!("folders-change-icon"),
                        true,
                        MenuRowAction::ChangeFolderIcon(folder_id),
                        map_icon_role(folder_menu_icon(FolderMenuLabel::Folder(
                            FoldersText::ChangeIcon,
                        ))),
                    );
                }
            }
        }
        FolderMenuLevel::Live | FolderMenuLevel::LiveInterval | FolderMenuLevel::LiveFilter => {
            for (idx, row) in super::live_options::live_menu_rows(folder, level)
                .into_iter()
                .enumerate()
            {
                if let super::live_options::LiveMenuContent::Submenu(target) = row.content {
                    push_folder_submenu(
                        &mut out,
                        &mut row_idx,
                        if target == FolderMenuLevel::LiveInterval {
                            "live-interval-options"
                        } else {
                            "live-filter-options"
                        },
                        row.label,
                        true,
                        None,
                        target,
                    );
                } else {
                    let action = row.content.action(folder);
                    push_folder_leaf(
                        &mut out,
                        &mut row_idx,
                        ("live-option", idx),
                        row.label,
                        action.is_some(),
                        action.unwrap_or(MenuRowAction::Dismiss),
                        None,
                    );
                }
            }
            for (idx, item) in items
                .iter()
                .enumerate()
                .filter(|_| level == FolderMenuLevel::Live)
            {
                if item.section != FolderMenuSection::Live {
                    continue;
                }
                if item.separator {
                    out.push(MenuSeparator::new().into_any_element());
                }
                let icon = map_icon_role(folder_menu_icon(item.label));
                push_folder_leaf(
                    &mut out,
                    &mut row_idx,
                    ("folder-live", idx),
                    kr_i18n::text(item.label.fluent_id()),
                    item.enabled,
                    MenuRowAction::FolderCommand {
                        folder: folder_id,
                        kind: item.command,
                        space: None,
                        live_provider: item.live_provider,
                    },
                    icon,
                );
            }
        }
        FolderMenuLevel::Move => {
            for (idx, item) in items.iter().enumerate() {
                if item.section != FolderMenuSection::Move {
                    continue;
                }
                if item.workspaces {
                    push_folder_submenu(
                        &mut out,
                        &mut row_idx,
                        "folder-move-workspaces",
                        kr_i18n::text(item.label.fluent_id()),
                        !spaces.is_empty(),
                        map_icon_role(folder_menu_icon(item.label)),
                        FolderMenuLevel::MoveWorkspaces,
                    );
                } else {
                    let icon = map_icon_role(folder_menu_icon(item.label));
                    push_folder_leaf(
                        &mut out,
                        &mut row_idx,
                        ("folder-move-root", idx),
                        kr_i18n::text(item.label.fluent_id()),
                        item.enabled,
                        MenuRowAction::FolderCommand {
                            folder: folder_id,
                            kind: item.command,
                            space: None,
                            live_provider: None,
                        },
                        icon,
                    );
                }
            }
        }
        FolderMenuLevel::MoveWorkspaces => {
            for (idx, space) in spaces.iter().enumerate() {
                let Some(space_id) = space.id else {
                    continue;
                };
                let current_idx = row_idx;
                row_idx += 1;
                let on_click_action = Rc::clone(on_action);
                let on_hover_action = Rc::clone(on_action);
                let mut row = MenuRow::new(
                    ("folder-move-space", idx),
                    SharedString::from(space.name.clone()),
                )
                .selected(flyout.selected_row == Some(current_idx))
                .on_hover(move |&hovered, window, cx| {
                    on_hover_action(
                        MenuRowAction::HoverRow {
                            row_idx: current_idx,
                            target: None,
                            hovered,
                        },
                        window,
                        cx,
                    );
                });
                if space.glyph.is_empty() {
                    row = row.icon(IconRole::Home);
                } else {
                    row = row.glyph(
                        SharedString::from(space.glyph.clone()),
                        (space.color.a() > 0).then(|| core_color_to_rgba(space.color)),
                    );
                }
                let el = row
                    .on_click(move |_, window, cx| {
                        on_click_action(
                            MenuRowAction::FolderCommand {
                                folder: folder_id,
                                kind: FolderCommandKind::Move,
                                space: Some(space_id),
                                live_provider: None,
                            },
                            window,
                            cx,
                        );
                    })
                    .into_any_element();
                out.push(wrap_measured_row(current_idx, flyout.row_bounds, el));
            }
        }
    }

    out
}

//! Horizontal tab strip folder-chip measurement/rendering and attached-tab
//! shape/flare path helpers (`tab_list.cpp:834-840, 873-913, 952-970`).

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Div, Font, IntoElement, Path, PathBuilder, Pixels, Rgba, Role,
    SharedString, Stateful, TextRun, Window, canvas, div, point, px,
};
use kr_core::{core::ids::FolderId, model::multi_page::split::MAX_SPLIT_MEMBERS};
use kr_ui::{
    EllipsisCache, HoverFill, Icon, IconRole, IconView, Theme, tokens::tabs::HORIZONTAL_TABS,
};

use crate::{
    chrome::caption_controls::CaptionControlsCollector,
    header::ToolbarColors,
    sidebar::tab_drag::{DragSlotKey, DragSlotRecorder},
};

/// Cached GPUI `Path` pair for the left and right `activeFlare` concave corners.
#[derive(Default)]
pub(crate) struct FlarePathCache {
    bounds: Option<Bounds<Pixels>>,
    left: Option<Path>,
    right: Option<Path>,
}

/// Geometry and container-group properties for one horizontal folder chip.
pub(crate) struct FolderChipLayout {
    pub(crate) slot_index: usize,
    pub(crate) id: FolderId,
    pub(crate) collapsed: bool,
    pub(crate) width: f32,
    pub(crate) strip_h: f32,
    pub(crate) pill_h: f32,
    pub(crate) outer_ml: Pixels,
    pub(crate) outer_mr: Pixels,
    pub(crate) pad: f32,
    pub(crate) tab_radius: Pixels,
    pub(crate) group_fill: Option<Div>,
}

/// Measures and caches horizontal folder chip width (`FolderChipWidth`,
/// `tab_list.cpp:952-970`).
pub(crate) fn measure_folder_chip_width(
    cache: &mut HashMap<(String, u32), f32>,
    title: &str,
    font: &Font,
    font_size: Pixels,
    theme: &Theme,
    window: &Window,
) -> f32 {
    let size_key = f32::from(font_size).to_bits();
    if let Some(&cached) = cache.get(&(title.to_owned(), size_key)) {
        return cached;
    }
    let h = HORIZONTAL_TABS;
    let s = &theme.spacing;
    let text_w = if title.is_empty() {
        0.0
    } else {
        let run = TextRun {
            len: title.len(),
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .layout_line(title, font_size, &[run], None);
        f32::from(line.width)
    };
    let chip_w = f32::from(h.folder_chip_max_width).min(
        (2.0 * (f32::from(s.tab_padding) + f32::from(h.group_padding))
            + text_w
            + f32::from(h.chevron_gap)
            + f32::from(h.folder_chevron_size))
        .ceil(),
    );
    if cache.len() > 128 {
        cache.clear();
    }
    cache.insert((title.to_owned(), size_key), chip_w);
    chip_w
}

/// Renders one horizontal folder chip row inside its optional group container.
#[expect(
    clippy::too_many_arguments,
    reason = "Folder chip rendering combines row geometry, typography, retained ellipsis cache, drag/caption probes, and click handler"
)]
pub(crate) fn render_folder_chip(
    chip: FolderChipLayout,
    raw_name: SharedString,
    colors: ToolbarColors,
    theme: &Theme,
    font: &Font,
    font_size: Pixels,
    ellipsis: &mut EllipsisCache,
    recorder: &Rc<RefCell<DragSlotRecorder>>,
    caption_collector: &Rc<RefCell<CaptionControlsCollector>>,
    window: &Window,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let h = HORIZONTAL_TABS;
    let pad_in = f32::from(theme.spacing.tab_padding);
    let chev_w = f32::from(h.chevron_gap) + f32::from(h.folder_chevron_size);
    let text_w = (chip.width - 2.0 * pad_in - chev_w).max(0.0);
    let display_name = if text_w > 0.0 {
        ellipsis.truncate(
            &raw_name,
            px(text_w),
            font_size,
            font,
            colors.text.into(),
            window,
        )
    } else {
        raw_name.clone()
    };
    let chevron_role = if chip.collapsed {
        IconRole::ChevronRight
    } else {
        IconRole::ChevronDown
    };
    let rec_paint = Rc::clone(recorder);
    let cap_paint = Rc::clone(caption_collector);
    let slot_index = chip.slot_index;
    let slot_key = DragSlotKey::Folder(chip.id);
    let probe = canvas(
        move |bounds, _, _| {
            rec_paint.borrow_mut().record_slot(
                slot_index,
                slot_key,
                bounds,
                true,
                [None; MAX_SPLIT_MEMBERS],
            );
            cap_paint.borrow_mut().push_horizontal_tab(bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    let hover = colors.hover;

    div()
        .id(("h-folder", chip.id.get()))
        .role(Role::Button)
        .aria_label(raw_name)
        .relative()
        .flex_none()
        .ml(chip.outer_ml)
        .mr(chip.outer_mr)
        .w(px(chip.width))
        .h(px(chip.strip_h))
        .flex()
        .items_center()
        .children(chip.group_fill)
        .child(probe)
        .child(
            div()
                .relative()
                .w_full()
                .mx(px(chip.pad))
                .h(px(chip.pill_h))
                .px(theme.spacing.tab_padding)
                .rounded(chip.tab_radius)
                .child(HoverFill::button(hover, chip.tab_radius))
                .flex()
                .items_center()
                .gap(h.chevron_gap)
                .font_family(theme.typography.family.clone())
                .text_size(font_size)
                .text_color(colors.text)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(display_name),
                )
                .child(
                    IconView::new(Icon::Role(chevron_role))
                        .size(h.folder_chevron_size)
                        .color(colors.icon)
                        .surface(colors.surface),
                ),
        )
        .on_click(on_click)
}

/// Renders the attached active tab body (`tab_list.cpp:834-840`): top to the
/// strip's bottom edge, top corners `radius.tab`, bottom corners square.
pub(crate) fn render_attached_shape(
    pill_h: f32,
    strip_h: f32,
    tab_radius: Pixels,
    shape_fill: Rgba,
) -> Div {
    let h = HORIZONTAL_TABS;
    let shape_h = pill_h.max(strip_h - ((strip_h - pill_h) / 2.0).max(0.0));
    div()
        .absolute()
        .left(h.active_flare)
        .right(h.active_flare)
        .bottom_0()
        .h(px(shape_h))
        .rounded_tl(tab_radius)
        .rounded_tr(tab_radius)
        .bg(shape_fill)
}

/// Renders the cached left and right concave `activeFlare` corner paths along
/// the bottom of an attached active tab (`EnsureFlares`, `tab_list.cpp:873-913`).
pub(crate) fn render_attached_flares(
    cache: Rc<RefCell<FlarePathCache>>,
    shape_fill: Rgba,
) -> impl IntoElement {
    let h = HORIZONTAL_TABS;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let (left_path, right_path) = {
                let mut guard = cache.borrow_mut();
                let rebuild = guard.bounds.is_none_or(|b| b != bounds);
                if rebuild {
                    let r = f32::from(h.active_flare);
                    let (left, right) = build_flare_paths(bounds, r);
                    guard.bounds = Some(bounds);
                    guard.left = left;
                    guard.right = right;
                }
                (guard.left.clone(), guard.right.clone())
            };
            if let Some(p) = left_path {
                window.paint_path(p, shape_fill);
            }
            if let Some(p) = right_path {
                window.paint_path(p, shape_fill);
            }
        },
    )
    .absolute()
    .left_0()
    .right_0()
    .bottom_0()
    .h(h.active_flare)
}

/// Builds the left and right `r × r` concave `activeFlare` corner paths
/// (`EnsureFlares`, `tab_list.cpp:873-913`).
fn build_flare_paths(bounds: Bounds<Pixels>, flare: f32) -> (Option<Path>, Option<Path>) {
    let r = flare
        .min(f32::from(bounds.size.width) / 2.0)
        .min(f32::from(bounds.size.height));
    if r <= 0.0 {
        return (None, None);
    }
    let x0 = f32::from(bounds.origin.x);
    let x1 = x0 + f32::from(bounds.size.width);
    let y1 = f32::from(bounds.origin.y) + f32::from(bounds.size.height);
    let y0 = y1 - r;
    let radii = point(px(r), px(r));

    // Left flare: square `[x0, x0+r] × [y0, y1]` minus quarter disc centred at `(x0, y0)`.
    let mut left_builder = PathBuilder::fill();
    left_builder.move_to(point(px(x0 + r), px(y0)));
    left_builder.line_to(point(px(x0 + r), px(y1)));
    left_builder.line_to(point(px(x0), px(y1)));
    left_builder.arc_to(radii, px(0.0), false, false, point(px(x0 + r), px(y0)));
    left_builder.close();

    // Right flare: square `[x1-r, x1] × [y0, y1]` minus quarter disc centred at `(x1, y0)`.
    let mut right_builder = PathBuilder::fill();
    right_builder.move_to(point(px(x1 - r), px(y0)));
    right_builder.line_to(point(px(x1 - r), px(y1)));
    right_builder.line_to(point(px(x1), px(y1)));
    right_builder.arc_to(radii, px(0.0), false, true, point(px(x1 - r), px(y0)));
    right_builder.close();

    (left_builder.build().ok(), right_builder.build().ok())
}

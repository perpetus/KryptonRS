//! Single tab row (including split-pane rows and folder-indented tabs) in the
//! vertical sidebar (ported from `tab_list.cpp` and `tab_list_drag.cpp`).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Corners, IntoElement, MouseButton, MouseDownEvent,
    ObjectFit, Pixels, Point, RenderImage, RenderOnce, Rgba, Role, SharedString, Window, canvas,
    div, img, px,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    model::multi_page::split::MAX_SPLIT_MEMBERS,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ContainerMarker, ContainerMarkerOrientation, Icon, IconButton, IconRole,
    IconSurface, IconView,
    tokens::chrome::{ICON_PACKS, SLEEPING_TAB_OPACITY},
};

use crate::sidebar::tab_drag::{DragSlotRecorder, gpui_bounds_to_rect};

/// Hover group shared by a row and its close button.
const GROUP: &str = "tab-row";

/// Renders a resolved favicon bitmap or the pack [`IconRole::Globe`] fallback
/// (`tab_list.cpp:1436, 1868-1872`, `favorites_grid.cpp:365-372`,
/// `tab_list_split.cpp:339-348`).
pub(crate) fn render_site_icon(
    favicon: Option<Arc<RenderImage>>,
    color: Rgba,
    surface: IconSurface,
    icon_size: Pixels,
) -> AnyElement {
    if let Some(image) = favicon {
        img(image)
            .w(icon_size)
            .h(icon_size)
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else {
        IconView::new(Icon::Role(IconRole::Globe))
            .size(icon_size)
            .color(color)
            .surface(surface)
            .into_any_element()
    }
}

/// What a click on part of the row runs.
type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// What a primary mouse-down on a row or split pane runs to arm a drag.
/// Arguments: `(optional_pane_id, mouse_position, row_origin, row_width, row_height)`.
type DragPressHandler = Box<
    dyn Fn(Option<TabId>, Point<Pixels>, Point<Pixels>, f32, f32, &mut Window, &mut App) + 'static,
>;

/// Shared cell recording per-pane window-space hit bounds during paint.
type PaneBoundsCell = Rc<RefCell<[Option<(TabId, Rect)>; MAX_SPLIT_MEMBERS]>>;

/// What a middle-click or right-click handler runs.
type MouseHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

/// What a pointer enter/exit handler runs for tab hover previews.
/// Arguments: `(hovered, painted_surface_bounds)`.
type HoverHandler = Box<dyn Fn(bool, Option<Bounds<Pixels>>, &mut Window, &mut App) + 'static>;

/// One pane inside a split-group tab row.
pub(crate) struct SplitPaneView {
    pub(crate) id: TabId,
    pub(crate) title: SharedString,
    pub(crate) favicon: Option<Arc<RenderImage>>,
    pub(crate) active: bool,
    pub(crate) on_activate: ClickHandler,
    pub(crate) on_hover: Option<HoverHandler>,
}

/// One tab (or split-group row) in the sidebar's virtualized list.
///
/// The row owns the gap below it, because `uniform_list` measures one row and
/// assumes the rest match.
#[derive(IntoElement)]
pub(crate) struct TabRow {
    id: TabId,
    slot_index: usize,
    title: SharedString,
    display_title: SharedString,
    favicon: Option<Arc<RenderImage>>,
    active: bool,
    sleeping: bool,
    crashed: bool,
    attention: bool,
    icon_only: bool,
    narrow_rail: bool,
    depth_inset: f32,
    container_color: Option<Rgba>,
    position: usize,
    count: usize,
    split_panes: Vec<SplitPaneView>,
    recorder: Option<Rc<RefCell<DragSlotRecorder>>>,
    on_activate: Option<ClickHandler>,
    on_close: Option<ClickHandler>,
    on_drag_press: Option<DragPressHandler>,
    on_middle_click: Option<MouseHandler>,
    on_context_menu: Option<MouseHandler>,
    on_hover: Option<HoverHandler>,
}

impl TabRow {
    pub(crate) fn new(
        id: TabId,
        slot_index: usize,
        title: SharedString,
        display_title: SharedString,
    ) -> Self {
        Self {
            id,
            slot_index,
            title,
            display_title,
            favicon: None,
            active: false,
            sleeping: false,
            crashed: false,
            attention: false,
            icon_only: false,
            narrow_rail: false,
            depth_inset: 0.0,
            container_color: None,
            position: 1,
            count: 1,
            split_panes: Vec::new(),
            recorder: None,
            on_activate: None,
            on_close: None,
            on_drag_press: None,
            on_middle_click: None,
            on_context_menu: None,
            on_hover: None,
        }
    }

    pub(crate) const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(crate) fn favicon(mut self, favicon: Option<Arc<RenderImage>>) -> Self {
        self.favicon = favicon;
        self
    }

    pub(crate) const fn sleeping(mut self, sleeping: bool) -> Self {
        self.sleeping = sleeping;
        self
    }

    pub(crate) const fn crashed(mut self, crashed: bool) -> Self {
        self.crashed = crashed;
        self
    }

    pub(crate) const fn attention(mut self, attention: bool) -> Self {
        self.attention = attention;
        self
    }

    pub(crate) const fn icon_only(mut self, icon_only: bool, narrow_rail: bool) -> Self {
        self.icon_only = icon_only;
        self.narrow_rail = narrow_rail;
        self
    }

    pub(crate) const fn depth_inset(mut self, inset: f32) -> Self {
        self.depth_inset = inset;
        self
    }

    pub(crate) const fn container_color(mut self, color: Option<Rgba>) -> Self {
        self.container_color = color;
        self
    }

    /// The row's 1-based place among `count` tabs, for screen readers.
    pub(crate) const fn position(mut self, position: usize, count: usize) -> Self {
        self.position = position;
        self.count = count;
        self
    }

    pub(crate) fn split_panes(mut self, panes: Vec<SplitPaneView>) -> Self {
        self.split_panes = panes;
        self
    }

    pub(crate) fn recorder(mut self, recorder: Rc<RefCell<DragSlotRecorder>>) -> Self {
        self.recorder = Some(recorder);
        self
    }

    pub(crate) fn on_activate(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_close(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_drag_press(
        mut self,
        handler: impl Fn(Option<TabId>, Point<Pixels>, Point<Pixels>, f32, f32, &mut Window, &mut App)
        + 'static,
    ) -> Self {
        self.on_drag_press = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_middle_click(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_middle_click = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_context_menu(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_context_menu = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_hover(
        mut self,
        handler: impl Fn(bool, Option<Bounds<Pixels>>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for TabRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let hover = theme.palette.tab_hover;
        let raw_id = self.id.get();
        let row_height = if self.narrow_rail && self.icon_only {
            px(kr_core::metrics::sidebar::NARROW_RAIL_TILE)
        } else {
            theme.resolve_row_height(theme.spacing.tab_height)
        };
        let radius = theme.resolve_radius(theme.radii.tab);
        let text_color = if self.active {
            theme.palette.text
        } else {
            theme.chrome_ink.text
        };
        let icon_color = if self.active {
            theme.palette.icon
        } else {
            theme.chrome_ink.icon
        };
        let content_opacity = if self.sleeping && !self.active && !theme.system.high_contrast {
            SLEEPING_TAB_OPACITY
        } else {
            1.0
        };

        let container_marker = self.container_color.map(|color| {
            ContainerMarker::new(color, Corners::all(radius))
                .orientation(ContainerMarkerOrientation::Vertical)
        });

        let row_bounds_cell: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
        let pane_bounds_cell: PaneBoundsCell = Rc::new(RefCell::new([None; MAX_SPLIT_MEMBERS]));
        let slot_index = self.slot_index;
        let recorder_for_paint = self.recorder.clone();
        let row_bounds_paint = Rc::clone(&row_bounds_cell);
        let pane_bounds_paint = Rc::clone(&pane_bounds_cell);
        let bounds_probe = canvas(
            move |bounds, _, _| {
                *row_bounds_paint.borrow_mut() = Some(bounds);
                if let Some(rec) = &recorder_for_paint {
                    let panes = *pane_bounds_paint.borrow();
                    rec.borrow_mut()
                        .record_slot(slot_index, bounds, false, panes);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let on_drag_press_shared = self.on_drag_press.map(Rc::new);

        let row = if !self.split_panes.is_empty() && !self.icon_only {
            // Multi-page split row: each pane has its own click/drag surface and
            // paint-time bounds for per-pane split drops (`tab_list_drag.cpp:165-176, 527-536`).
            let pane_elements: Vec<_> = self
                .split_panes
                .into_iter()
                .enumerate()
                .take(MAX_SPLIT_MEMBERS)
                .map(|(pane_idx, pane)| {
                    let pane_id = pane.id;
                    let pane_cell: Rc<RefCell<Option<Bounds<Pixels>>>> =
                        Rc::new(RefCell::new(None));
                    let pane_cell_paint = Rc::clone(&pane_cell);
                    let pane_bounds_sink = Rc::clone(&pane_bounds_cell);
                    let recorder_pane = self.recorder.clone();
                    let row_bounds_for_pane = Rc::clone(&row_bounds_cell);
                    let pane_probe = canvas(
                        move |bounds, _, _| {
                            *pane_cell_paint.borrow_mut() = Some(bounds);
                            let mut panes = pane_bounds_sink.borrow_mut();
                            if let Some(slot) = panes.get_mut(pane_idx) {
                                *slot = Some((pane_id, gpui_bounds_to_rect(bounds)));
                            }
                            if let Some(rec) = &recorder_pane
                                && let Some(row_b) = *row_bounds_for_pane.borrow()
                            {
                                rec.borrow_mut()
                                    .record_slot(slot_index, row_b, false, *panes);
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();

                    let pane_drag = on_drag_press_shared.clone();
                    let pane_cell_down = Rc::clone(&pane_cell);
                    let pane_cell_hover = Rc::clone(&pane_cell);
                    let pane_bg = if pane.active {
                        theme.palette.tab_active
                    } else {
                        Rgba {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }
                    };
                    div()
                        .id(("split-pane", pane_id.get()))
                        .role(Role::Tab)
                        .aria_label(pane.title.clone())
                        .aria_selected(pane.active)
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .px(px(6.0))
                        .rounded(radius)
                        .bg(pane_bg)
                        .hover(move |s| s.bg(hover))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                            if let Some(handler) = &pane_drag {
                                let (origin, w, h) = pane_cell_down.borrow().map_or(
                                    (event.position, 120.0, 32.0),
                                    |b| {
                                        (
                                            b.origin,
                                            f32::from(b.size.width),
                                            f32::from(b.size.height),
                                        )
                                    },
                                );
                                handler(Some(pane_id), event.position, origin, w, h, window, cx);
                            }
                        })
                        .on_click(pane.on_activate)
                        .when_some(pane.on_hover, move |el, handler| {
                            el.on_hover(move |hovered, window, cx| {
                                let bounds = *pane_cell_hover.borrow();
                                handler(*hovered, bounds, window, cx);
                            })
                        })
                        .child(pane_probe)
                        .child(render_site_icon(
                            pane.favicon,
                            icon_color,
                            IconSurface::Chrome,
                            theme.spacing.icon_size,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_color(text_color)
                                .text_size(theme.scale_font(theme.typography.size_small))
                                .child(pane.title),
                        )
                })
                .collect();

            div()
                .id(("tab", raw_id))
                .role(Role::Tab)
                .aria_label(self.title)
                .aria_selected(self.active)
                .aria_position_in_set(self.position)
                .aria_size_of_set(self.count)
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .gap(px(2.0))
                .rounded(radius)
                .when(self.active, |el| el.bg(theme.palette.pill))
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_mouse_down(MouseButton::Middle, handler)
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .child(bounds_probe)
                .children(container_marker)
                .children(pane_elements)
        } else if self.icon_only {
            let favicon = render_site_icon(
                self.favicon,
                icon_color,
                IconSurface::Chrome,
                theme.spacing.icon_size,
            );
            let drag_cell = Rc::clone(&row_bounds_cell);
            let hover_cell = Rc::clone(&row_bounds_cell);
            let drag_handler = on_drag_press_shared;

            div()
                .id(("tab", raw_id))
                .role(Role::Tab)
                .aria_label(self.title)
                .aria_selected(self.active)
                .aria_position_in_set(self.position)
                .aria_size_of_set(self.count)
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius)
                .when(self.active, |el| el.bg(theme.palette.tab_active))
                .when(!self.active, |el| el.hover(move |style| style.bg(hover)))
                .when_some(self.on_hover, move |el, handler| {
                    el.on_hover(move |hovered, window, cx| {
                        let bounds = *hover_cell.borrow();
                        handler(*hovered, bounds, window, cx);
                    })
                })
                .when_some(drag_handler, move |el, handler| {
                    el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        let (origin, w, h) = drag_cell
                            .borrow()
                            .map_or((event.position, 40.0, f32::from(row_height)), |b| {
                                (b.origin, f32::from(b.size.width), f32::from(b.size.height))
                            });
                        handler(None, event.position, origin, w, h, window, cx);
                    })
                })
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_mouse_down(MouseButton::Middle, handler)
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .when_some(self.on_activate, |el, handler| el.on_click(handler))
                .child(bounds_probe)
                .children(container_marker)
                .child(div().opacity(content_opacity).child(favicon))
        } else {
            let favicon = render_site_icon(
                self.favicon,
                icon_color,
                IconSurface::Chrome,
                theme.spacing.icon_size,
            );
            let status_icon = (self.crashed || self.attention).then(|| {
                let role = if self.crashed {
                    IconRole::Warning
                } else {
                    IconRole::Pin
                };
                div().flex_none().opacity(content_opacity).child(
                    IconView::new(Icon::Role(role))
                        .size(theme.spacing.icon_size)
                        .color(icon_color)
                        .surface(IconSurface::Chrome),
                )
            });
            let close =
                IconButton::new(("close-tab", raw_id), Icon::Close, t!("sidebar-close-tab"))
                    .size(theme.spacing.close_button_size)
                    .icon_size(ICON_PACKS.tab_close_size)
                    .color(icon_color)
                    .when(!self.active, |button| button.revealed_by(GROUP))
                    .when_some(self.on_close, |button, handler| {
                        // A close must not also activate or start dragging the tab underneath.
                        button.on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx);
                        })
                    });
            let close_wrap = div()
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(close);
            let drag_cell = Rc::clone(&row_bounds_cell);
            let hover_cell = Rc::clone(&row_bounds_cell);
            let drag_handler = on_drag_press_shared;
            let leading_pad = if self.depth_inset > 0.0 {
                px(self.depth_inset)
            } else {
                theme.spacing.tab_padding
            };

            div()
                .id(("tab", raw_id))
                .role(Role::Tab)
                .aria_label(self.title)
                .aria_selected(self.active)
                .aria_position_in_set(self.position)
                .aria_size_of_set(self.count)
                .group(GROUP)
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .gap(theme.spacing.tab_icon_gap)
                .pl(leading_pad)
                .pr(theme.spacing.tab_padding / 2.0)
                .rounded(radius)
                .text_color(text_color)
                .font_family(theme.typography.family.clone())
                .text_size(theme.scale_font(theme.typography.size))
                .when(self.active, |el| el.bg(theme.palette.tab_active))
                .when(!self.active, |el| el.hover(move |style| style.bg(hover)))
                .when_some(self.on_hover, move |el, handler| {
                    el.on_hover(move |hovered, window, cx| {
                        let bounds = *hover_cell.borrow();
                        handler(*hovered, bounds, window, cx);
                    })
                })
                .when_some(drag_handler, move |el, handler| {
                    el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        let (origin, w, h) = drag_cell
                            .borrow()
                            .map_or((event.position, 200.0, f32::from(row_height)), |b| {
                                (b.origin, f32::from(b.size.width), f32::from(b.size.height))
                            });
                        handler(None, event.position, origin, w, h, window, cx);
                    })
                })
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_mouse_down(MouseButton::Middle, handler)
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .when_some(self.on_activate, |el, handler| el.on_click(handler))
                .child(bounds_probe)
                .children(container_marker)
                .child(div().flex_none().opacity(content_opacity).child(favicon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .opacity(content_opacity)
                        .child(self.display_title),
                )
                .children(status_icon)
                .child(close_wrap)
        };

        div()
            .id(("tab-slot", raw_id))
            .h(row_height + theme.spacing.tab_gap)
            .pb(theme.spacing.tab_gap)
            .child(row)
    }
}

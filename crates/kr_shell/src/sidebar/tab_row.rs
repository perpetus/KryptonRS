//! Single tab row (including split-pane rows and folder-indented tabs) in the
//! vertical sidebar (ported from `tab_list.cpp` and `tab_list_drag.cpp`).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Corners, ElementId, FocusHandle, IntoElement, LineLayout,
    MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, RenderImage, RenderOnce, Rgba, Role,
    SharedString, WeakEntity, Window, canvas, div, img, px,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    model::{menu::MenuKind, multi_page::split::MAX_SPLIT_MEMBERS},
    presentation::folder_guides::FolderGuides,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ChromeInk, ContainerMarker, ContainerMarkerOrientation, FadeText, FocusStop,
    HoverFill, HoverLink, Icon, IconButton, IconRole, IconSurface, IconView,
    tokens::{
        chrome::{ICON_PACKS, SLEEPING_TAB_OPACITY},
        inbox::{ROW_DETAIL_OPACITY, ROW_DETAIL_SIZE},
        menus::MENU_LINE_HEIGHT,
        tabs::{SPLIT_VIEW, TAB_HOVER},
    },
};

use crate::{
    ShellSession,
    chrome::tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    header::seamless_motion::SeamlessBandMotion,
    sidebar::{
        folder_guides::folder_guide_lines,
        pinned_reset::{self, ResetHover},
        split_box::SplitBox,
        tab_audio::TabAudio,
        tab_drag::{DragSlotKey, DragSlotRecorder, gpui_bounds_to_rect},
    },
};

/// Hover group shared by a split row and its close buttons.
const SPLIT_GROUP: &str = "split-tab-row";

#[derive(Default)]
struct SplitFill {
    hovered: bool,
    motion: RefCell<SeamlessBandMotion>,
}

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
    pub(crate) container_color: Option<Rgba>,
    pub(crate) on_activate: Option<ClickHandler>,
    pub(crate) session: WeakEntity<ShellSession>,
}

impl SplitPaneView {
    fn close(&self) -> impl Fn(&mut App) + use<> {
        let session = self.session.clone();
        let id = self.id;
        move |cx| {
            let session = session.clone();
            cx.defer(move |cx| {
                let Some(session) = session.upgrade() else {
                    return;
                };
                let live = session.read(cx);
                if live.store().multi_page().split_for_tab(id).is_some() {
                    crate::session::commands::request(
                        &session.downgrade(),
                        kr_core::command::UiCommand::Tabs(
                            kr_core::command::tabs::TabAction::Close(id),
                        ),
                        kr_core::command::CommandOrigin::User,
                        cx,
                    );
                }
            });
        }
    }
}

#[derive(Clone, Copy)]
struct HorizontalSplit {
    width: Pixels,
    height: Pixels,
    attached: bool,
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
    title_line: Option<(Arc<LineLayout>, f32, f32)>,
    detail: Option<SharedString>,
    rename: Option<gpui::Entity<crate::session::rename::RenameEditor>>,
    favicon: Option<Arc<RenderImage>>,
    active: bool,
    chrome_ink: Option<ChromeInk>,
    sleeping: bool,
    crashed: bool,
    attention: bool,
    icon_only: bool,
    narrow_rail: bool,
    depth_inset: f32,
    folder_guides: FolderGuides,
    container_color: Option<Rgba>,
    position: usize,
    count: usize,
    split_panes: Vec<SplitPaneView>,
    horizontal_split: Option<HorizontalSplit>,
    recorder: Option<Rc<RefCell<DragSlotRecorder>>>,
    decorative: bool,
    focus: Option<FocusHandle>,
    on_activate: Option<ClickHandler>,
    on_close: Option<ClickHandler>,
    on_drag_press: Option<DragPressHandler>,
    on_middle_click: Option<ClickHandler>,
    audio: Option<TabAudio>,
    on_mute: Option<ClickHandler>,
    on_reset: Option<ClickHandler>,
    on_context_menu: Option<MouseHandler>,
    on_hover: Option<HoverHandler>,
}

impl TabRow {
    pub(crate) fn new(
        id: TabId,
        slot_index: usize,
        title: SharedString,
        title_line: Option<(Arc<LineLayout>, f32, f32)>,
    ) -> Self {
        Self {
            id,
            slot_index,
            title,
            title_line,
            detail: None,
            rename: None,
            favicon: None,
            active: false,
            chrome_ink: None,
            sleeping: false,
            crashed: false,
            attention: false,
            icon_only: false,
            narrow_rail: false,
            depth_inset: 0.0,
            folder_guides: FolderGuides::default(),
            container_color: None,
            position: 1,
            count: 1,
            split_panes: Vec::new(),
            horizontal_split: None,
            recorder: None,
            decorative: false,
            focus: None,
            on_activate: None,
            on_close: None,
            on_drag_press: None,
            on_middle_click: None,
            audio: None,
            on_mute: None,
            on_reset: None,
            on_context_menu: None,
            on_hover: None,
        }
    }

    pub(crate) const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(crate) const fn chrome_ink(mut self, ink: ChromeInk) -> Self {
        self.chrome_ink = Some(ink);
        self
    }

    /// Makes this the row of its list that Tab reaches.
    pub(crate) fn focus(mut self, focus: Option<FocusHandle>) -> Self {
        self.focus = focus;
        self
    }

    /// A quiet second line under the title, on rows tall enough for one.
    pub(crate) fn detail(mut self, detail: Option<SharedString>) -> Self {
        self.detail = detail;
        self
    }

    pub(crate) fn rename(
        mut self,
        editor: Option<gpui::Entity<crate::session::rename::RenameEditor>>,
    ) -> Self {
        self.rename = editor;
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

    /// The lines of the folders around the row.
    pub(super) const fn folder_guides(mut self, guides: FolderGuides) -> Self {
        self.folder_guides = guides;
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

    pub(crate) const fn horizontal_split(
        mut self,
        width: Pixels,
        height: Pixels,
        attached: bool,
    ) -> Self {
        self.horizontal_split = Some(HorizontalSplit {
            width,
            height,
            attached,
        });
        self
    }

    /// Preserves artwork and text without retaining a model lease, editor, or input.
    pub(super) fn frozen_copy(&self) -> Self {
        Self {
            decorative: true,
            chrome_ink: self.chrome_ink,
            split_panes: self
                .split_panes
                .iter()
                .map(|pane| SplitPaneView {
                    id: pane.id,
                    title: pane.title.clone(),
                    favicon: pane.favicon.clone(),
                    active: pane.active,
                    container_color: pane.container_color,
                    on_activate: None,
                    session: pane.session.clone(),
                })
                .collect(),
            ..Self::new(
                self.id,
                self.slot_index,
                self.title.clone(),
                self.title_line.clone(),
            )
            .favicon(self.favicon.clone())
            .detail(self.detail.clone())
            .active(self.active)
            .sleeping(self.sleeping)
            .crashed(self.crashed)
            .attention(self.attention)
            .icon_only(self.icon_only, self.narrow_rail)
            .depth_inset(self.depth_inset)
            .folder_guides(self.folder_guides)
            .container_color(self.container_color)
        }
    }

    /// Whether `other` would produce the same decorative snapshot as `self`.
    pub(super) fn same_exit_artwork(&self, other: &Self) -> bool {
        let same_image = |a: Option<&Arc<RenderImage>>, b: Option<&Arc<RenderImage>>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        let same_title_line = match (&self.title_line, &other.title_line) {
            (Some((a, a3, a4)), Some((b, b3, b4))) => {
                Arc::ptr_eq(a, b) && a3.to_bits() == b3.to_bits() && a4.to_bits() == b4.to_bits()
            }
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        self.id == other.id
            && self.slot_index == other.slot_index
            && self.title == other.title
            && same_title_line
            && self.detail == other.detail
            && same_image(self.favicon.as_ref(), other.favicon.as_ref())
            && self.active == other.active
            && self.chrome_ink == other.chrome_ink
            && self.sleeping == other.sleeping
            && self.crashed == other.crashed
            && self.attention == other.attention
            && self.icon_only == other.icon_only
            && self.narrow_rail == other.narrow_rail
            && self.depth_inset.to_bits() == other.depth_inset.to_bits()
            && self.folder_guides == other.folder_guides
            && self.container_color == other.container_color
            && self.split_panes.len() == other.split_panes.len()
            && self
                .split_panes
                .iter()
                .zip(&other.split_panes)
                .all(|(a, b)| {
                    a.id == b.id
                        && a.title == b.title
                        && same_image(a.favicon.as_ref(), b.favicon.as_ref())
                        && a.active == b.active
                        && a.container_color == b.container_color
                })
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

    /// Runs when the middle button is pressed and released on the row.
    pub(crate) fn on_middle_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_middle_click = Some(Box::new(handler));
        self
    }

    /// Shows a mute button while the tab has sound.
    pub(crate) fn audio(
        mut self,
        audio: Option<TabAudio>,
        on_mute: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.audio = audio;
        self.on_mute = audio.is_some().then(|| Box::new(on_mute) as ClickHandler);
        self
    }

    /// Turns the icon into a way back to the pinned page.
    pub(crate) fn on_reset(
        mut self,
        handler: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    ) -> Self {
        self.on_reset = handler.map(|handler| Box::new(handler) as ClickHandler);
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

/// Passes on only the middle button's clicks.
pub(crate) fn middle_only(
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        if event.is_middle_click() {
            handler(event, window, cx);
        }
    }
}

impl RenderOnce for TabRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let retained = (!self.split_panes.is_empty() && !self.decorative).then(|| {
            window.use_keyed_state(("split-row-fill", self.id.get()), cx, |_, _| {
                SplitFill::default()
            })
        });
        let pane_focus: [Option<FocusHandle>; MAX_SPLIT_MEMBERS] = std::array::from_fn(|index| {
            let pane = self.split_panes.get(index).filter(|_| !self.decorative)?;
            let focus = window.use_keyed_state(("split-pane-focus", pane.id.get()), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            });
            Some(focus.read(cx).clone())
        });
        let reset = self
            .on_reset
            .filter(|_| !self.icon_only && !self.decorative && self.split_panes.is_empty())
            .map(|handler| {
                let hover =
                    window.use_keyed_state(("tab-reset-hover", self.id.get()), cx, |_, _| {
                        ResetHover::default()
                    });
                let progress = ResetHover::progress(&hover, window, cx);
                (handler, hover, progress)
            });
        // The close button comes and goes with the highlight.
        let close_link =
            (!self.active && !self.icon_only && !self.decorative && self.split_panes.is_empty())
                .then(|| HoverLink::keyed(("tab-hover", self.id.get()), window, cx));
        let theme = cx.theme();
        let hover = theme.palette.tab_hover;
        let raw_id = self.id.get();
        let interactive = !self.decorative;
        let row_height = if let Some(horizontal) = self.horizontal_split {
            horizontal.height
        } else if self.narrow_rail && self.icon_only {
            px(kr_core::metrics::sidebar::NARROW_RAIL_TILE)
        } else {
            theme.resolve_row_height(theme.spacing.tab_height)
        };
        let guides = folder_guide_lines(
            self.folder_guides,
            row_height,
            self.split_panes.is_empty(),
            theme,
        );
        let radius = theme.resolve_radius(theme.radii.tab);
        let ink = self.chrome_ink.unwrap_or(theme.chrome_ink);
        let text_color = if self.active {
            theme.palette.text
        } else {
            ink.text
        };
        let icon_color = if self.active {
            theme.palette.icon
        } else {
            ink.icon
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

        let horizontal = self.horizontal_split.is_some();
        let slot_index = self.slot_index;
        let slot_key = DragSlotKey::Tab(self.id);

        let row = if !self.split_panes.is_empty() {
            // Multi-page split row: each pane has its own click/drag surface and
            // paint-time bounds for per-pane split drops (`tab_list_drag.cpp:165-176, 527-536`).
            let logical_row_bounds = Rc::new(Cell::new(None));
            let pane_bounds_cell: PaneBoundsCell = Rc::new(RefCell::new([None; MAX_SPLIT_MEMBERS]));
            let bounds_probe = interactive.then(|| {
                let logical_row_probe = Rc::clone(&logical_row_bounds);
                let pane_bounds_paint = Rc::clone(&pane_bounds_cell);
                let recorder_for_paint = self.recorder.clone();
                canvas(
                    move |bounds, _, _| {
                        logical_row_probe.set(Some(bounds));
                        if let Some(rec) = &recorder_for_paint {
                            let panes = *pane_bounds_paint.borrow();
                            rec.borrow_mut()
                                .record_slot(slot_index, slot_key, bounds, horizontal, panes);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0()
            });
            let on_drag_press_shared = self.on_drag_press.map(Rc::new);
            let pane_count = self.split_panes.len().min(MAX_SPLIT_MEMBERS);
            let split_padding = if self.icon_only {
                px(0.0)
            } else {
                SPLIT_VIEW.row_padding
            };
            let split_indent = if self.icon_only {
                px(0.0)
            } else {
                (px(self.depth_inset) - theme.spacing.tab_padding).max(px(0.0))
            };
            let member_padding = if self.icon_only {
                px(0.0)
            } else {
                SPLIT_VIEW.member_padding + SPLIT_VIEW.member_content_padding
            };
            let row_width = self.horizontal_split.map_or_else(
                || window.viewport_size().width - 2.0 * theme.spacing.sidebar_padding,
                |strip| strip.width,
            );
            let count = f32::from(u8::try_from(pane_count).unwrap_or(1));
            let pane_width = (row_width - 2.0 * split_padding - split_indent) / count;
            let close_visible = !self.icon_only && pane_width >= SPLIT_VIEW.member_close_min_width;
            let tab_box = SplitBox::tab(self.active, theme);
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
                    let row_bounds_for_pane = Rc::clone(&logical_row_bounds);
                    let pane_probe = canvas(
                        move |bounds, window, _| {
                            *pane_cell_paint.borrow_mut() = Some(window.visual_bounds(bounds));
                            let mut panes = pane_bounds_sink.borrow_mut();
                            if let Some(slot) = panes.get_mut(pane_idx) {
                                *slot = Some((pane_id, gpui_bounds_to_rect(bounds)));
                            }
                            if let Some(rec) = &recorder_pane
                                && let Some(row_b) = row_bounds_for_pane.get()
                            {
                                rec.borrow_mut()
                                    .record_slot(slot_index, slot_key, row_b, horizontal, *panes);
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0();

                    let pane_drag = on_drag_press_shared.clone();
                    let pane_cell_down = Rc::clone(&pane_cell);
                    let pane_session = pane.session.clone();
                    let tooltip_session = pane.session.clone();
                    let tooltip_owner = ElementId::from(("split-pane", pane_id.get()));
                    let tooltip = pane.title.clone();
                    let close = Rc::new(pane.close());
                    let middle = Rc::new(Cell::new(false));
                    let middle_up = Rc::clone(&middle);
                    let middle_exit = Rc::clone(&middle);
                    let middle_outside = Rc::clone(&middle);
                    let middle_capture = Rc::clone(&middle);
                    let close_from_middle = Rc::clone(&close);
                    let close_size = theme.spacing.close_button_size.min(row_height);
                    let focus = pane_focus.get(pane_idx).and_then(Option::as_ref);
                    let focus_visible = focus.is_some_and(|focus| focus.is_focused(window));
                    let previous = pane_idx
                        .checked_sub(1)
                        .and_then(|index| pane_focus.get(index))
                        .and_then(Clone::clone);
                    let next = pane_focus.get(pane_idx + 1).and_then(Clone::clone);
                    div()
                        .id(("split-pane", pane_id.get()))
                        .when(interactive, |el| {
                            el.role(Role::Tab)
                                .aria_label(pane.title.clone())
                                .aria_selected(pane.active)
                                .aria_description(t!(
                                    "split-pane-position",
                                    position = pane_idx + 1,
                                    total = pane_count
                                ))
                                .aria_position_in_set(pane_idx + 1)
                                .aria_size_of_set(pane_count)
                        })
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .px(member_padding)
                        .rounded(radius)
                        .flex()
                        .items_center()
                        .gap(theme.spacing.tab_icon_gap)
                        .when(self.icon_only, Styled::justify_center)
                        .when_some(focus, |el, focus| {
                            el.track_focus(focus)
                                // Pointer activation leaves keyboard focus with the page.
                                .capture_any_mouse_down(|_, window, _| window.prevent_default())
                                .on_key_down(move |event, window, cx| {
                                    let target = match event.keystroke.key.as_str() {
                                        "left" => previous.as_ref(),
                                        "right" => next.as_ref(),
                                        _ => None,
                                    };
                                    if let Some(target) = target {
                                        target.focus(window, cx);
                                        cx.stop_propagation();
                                    }
                                })
                        })
                        .when(interactive, |el| {
                            el.on_mouse_down(MouseButton::Right, move |event, _, cx| {
                                cx.stop_propagation();
                                drop(pane_session.update(cx, |s, cx| {
                                    let anchor =
                                        s.surface_point_to_frame(!horizontal, event.position);
                                    let _menu = s.request_menu(
                                        MenuKind::Tab,
                                        pane_id.get(),
                                        anchor,
                                        event.modifiers.shift,
                                        cx,
                                    );
                                }));
                            })
                            .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                                middle.set(true);
                                cx.stop_propagation();
                            })
                            .on_mouse_up(MouseButton::Middle, move |_, _, cx| {
                                if middle_up.replace(false) {
                                    close_from_middle(cx);
                                    cx.stop_propagation();
                                }
                            })
                            .on_mouse_up_out(MouseButton::Middle, move |_, _, _| {
                                middle_outside.set(false);
                            })
                            .on_mouse_move(move |event, _, _| {
                                if event.pressed_button != Some(MouseButton::Middle) {
                                    middle_capture.set(false);
                                }
                            })
                            .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
                            .on_hover(move |hovered, window, cx| {
                                if !hovered {
                                    middle_exit.set(false);
                                    tooltip_leave(&tooltip_owner, cx);
                                } else if let Some(session) = tooltip_session.upgrade() {
                                    let host = Rc::clone(session.read(cx).host());
                                    tooltip_hover(
                                        tooltip_owner.clone(),
                                        tooltip.clone(),
                                        host,
                                        window,
                                        cx,
                                    );
                                }
                            })
                        })
                        .when_some(pane_drag, |el, handler| {
                            el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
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
                            })
                        })
                        .when_some(pane.on_activate, |el, handler| el.on_click(handler))
                        .child(tab_box.element(theme))
                        .when(interactive, |el| el.child(pane_probe))
                        .when_some(pane.container_color, |el, color| {
                            el.child(
                                ContainerMarker::new(color, Corners::all(radius)).orientation(
                                    if horizontal {
                                        ContainerMarkerOrientation::Horizontal
                                    } else {
                                        ContainerMarkerOrientation::Vertical
                                    },
                                ),
                            )
                        })
                        .child(render_site_icon(
                            pane.favicon,
                            icon_color,
                            IconSurface::Chrome,
                            theme.spacing.icon_size,
                        ))
                        .when(!self.icon_only, |el| {
                            el.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(text_color)
                                    .font_family(theme.typography.family.clone())
                                    .text_size(theme.scale_font(theme.typography.size))
                                    .child(pane.title),
                            )
                        })
                        .when(interactive && close_visible, |el| {
                            el.group_hover(SPLIT_GROUP, |style| {
                                style.pr(member_padding + close_size)
                            })
                            .child(
                                div()
                                    .id(("split-close-target", pane_id.get()))
                                    .invisible()
                                    .group_hover(SPLIT_GROUP, Styled::visible)
                                    .absolute()
                                    .right(member_padding)
                                    .top((row_height - close_size) / 2.0)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        IconButton::new(
                                            ("close-split-pane", pane_id.get()),
                                            Icon::Close,
                                            t!("sidebar-close-tab"),
                                        )
                                        .size(close_size)
                                        .icon_size(ICON_PACKS.tab_close_size)
                                        .color(icon_color)
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.stop_propagation();
                                                close(cx);
                                            },
                                        ),
                                    ),
                            )
                        })
                        .when(focus_visible, |pane| {
                            pane.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(radius)
                                    .border_1()
                                    .border_color(theme.palette.text),
                            )
                        })
                })
                .collect();

            let attached = self.horizontal_split.is_some_and(|strip| strip.attached);
            let base = if self.active && !attached {
                theme.palette.tab_active
            } else {
                Rgba::default()
            };
            let fill = retained.as_ref().map_or(base, |value| {
                let fill = value.read(cx);
                let target = if fill.hovered && !self.active {
                    hover
                } else {
                    base
                };
                let duration = if theme.animations_enabled(cx) && !attached {
                    theme.duration(TAB_HOVER.highlight_ms)
                } else {
                    std::time::Duration::ZERO
                };
                fill.motion
                    .borrow_mut()
                    .sample(Some(target), duration, window)
                    .unwrap_or(target)
            });
            div()
                .id(("tab", raw_id))
                .group(SPLIT_GROUP)
                .when(interactive, |el| {
                    el.role(Role::Tab)
                        .aria_label(self.title)
                        .aria_selected(self.active)
                        .aria_position_in_set(self.position)
                        .aria_size_of_set(self.count)
                })
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .pl(split_padding + split_indent)
                .pr(split_padding)
                .rounded(radius)
                .bg(fill)
                .when_some(retained, |row, fill| {
                    row.on_hover(move |hovered, _, cx| {
                        fill.update(cx, |state, cx| {
                            if state.hovered != *hovered {
                                state.hovered = *hovered;
                                cx.notify();
                            }
                        });
                    })
                })
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_aux_click(middle_only(handler))
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .children(bounds_probe)
                .children(pane_elements)
        } else if self.icon_only {
            let favicon = render_site_icon(
                self.favicon,
                icon_color,
                IconSurface::Chrome,
                theme.spacing.icon_size,
            );
            let row_bounds_cell = interactive.then(|| Rc::new(RefCell::new(None)));
            let bounds_probe = row_bounds_cell.as_ref().map(|cell| {
                let row_bounds_paint = Rc::clone(cell);
                let recorder_for_paint = self.recorder.clone();
                canvas(
                    move |bounds, window, _| {
                        *row_bounds_paint.borrow_mut() = Some(window.visual_bounds(bounds));
                        if let Some(rec) = &recorder_for_paint {
                            rec.borrow_mut().record_slot(
                                slot_index,
                                slot_key,
                                bounds,
                                horizontal,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0()
            });
            let hover_cell = row_bounds_cell.clone();
            let drag_cell = row_bounds_cell;

            div()
                .id(("tab", raw_id))
                .when(interactive, |el| {
                    el.role(Role::Tab)
                        .aria_label(self.title)
                        .aria_selected(self.active)
                        .aria_position_in_set(self.position)
                        .aria_size_of_set(self.count)
                })
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius)
                .when(self.active, |el| {
                    el.bg(theme.palette.tab_active)
                        .shadow(theme.control_shadows())
                })
                .when(interactive && !self.active, |el| {
                    el.child(HoverFill::new(hover, radius))
                })
                .when_some(self.on_hover, move |el, handler| {
                    el.on_hover(move |hovered, window, cx| {
                        let bounds = hover_cell.as_ref().and_then(|cell| *cell.borrow());
                        handler(*hovered, bounds, window, cx);
                    })
                })
                .when_some(self.on_drag_press, move |el, handler| {
                    el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        let (origin, w, h) = drag_cell
                            .as_ref()
                            .and_then(|cell| *cell.borrow())
                            .map_or_else(
                                || (event.position, 40.0, f32::from(row_height)),
                                |b| (b.origin, f32::from(b.size.width), f32::from(b.size.height)),
                            );
                        handler(None, event.position, origin, w, h, window, cx);
                    })
                })
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_aux_click(middle_only(handler))
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .when_some(self.on_activate, |el, handler| el.on_click(handler))
                .children(bounds_probe)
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
                div()
                    .flex_none()
                    .ml(theme.spacing.tab_icon_gap)
                    .opacity(content_opacity)
                    .child(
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
                    .when_some(close_link.clone(), IconButton::revealed_by)
                    .when(self.active, IconButton::tab_stop)
                    .when_some(self.on_close, |button, handler| {
                        // A close must not also activate or start dragging the tab underneath.
                        button.on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx);
                        })
                    });
            // C++ reserves a fixed close column at the row's trailing edge
            // (`tab_list.cpp`, column 6), with the title's star column directly before it.
            let close_wrap = div()
                .flex_none()
                .w(theme.spacing.close_button_size)
                .when(interactive, |el| {
                    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(close)
                })
                .when(!interactive && self.active, |el| {
                    el.flex().items_center().justify_center().child(
                        IconView::new(Icon::Close)
                            .size(ICON_PACKS.tab_close_size)
                            .color(icon_color),
                    )
                });
            let hint_progress = reset.as_ref().map_or(0.0, |(_, _, progress)| *progress);
            let has_reset = reset.is_some();
            let title_size = theme.scale_font(theme.typography.size);
            let detail_size = theme.scale_font(ROW_DETAIL_SIZE);
            let title_height = (title_size * MENU_LINE_HEIGHT).round();
            let detail_height = (detail_size * MENU_LINE_HEIGHT).round();
            let detail = self.detail.filter(|_| {
                self.rename.is_none() && !has_reset && title_height + detail_height <= row_height
            });
            let title_height = if detail.is_some() {
                title_height
            } else {
                row_height
            };
            let name = detail.as_ref().map_or_else(
                || self.title.clone(),
                |detail| SharedString::from(format!("{}, {detail}", self.title)),
            );
            let row_bounds_cell = interactive.then(|| Rc::new(RefCell::new(None)));
            let bounds_probe = row_bounds_cell.as_ref().map(|cell| {
                let row_bounds_paint = Rc::clone(cell);
                let recorder_for_paint = self.recorder.clone();
                canvas(
                    move |bounds, window, _| {
                        *row_bounds_paint.borrow_mut() = Some(window.visual_bounds(bounds));
                        if let Some(rec) = &recorder_for_paint {
                            rec.borrow_mut().record_slot(
                                slot_index,
                                slot_key,
                                bounds,
                                horizontal,
                                [None; MAX_SPLIT_MEMBERS],
                            );
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0()
            });
            let hover_cell = row_bounds_cell.clone();
            let drag_cell = row_bounds_cell;
            let leading_pad = if self.depth_inset > 0.0 {
                px(self.depth_inset)
            } else {
                theme.spacing.tab_padding
            };
            let reset_button = reset.map(|(handler, hover, _)| {
                pinned_reset::button(
                    self.id,
                    leading_pad,
                    row_height,
                    icon_color,
                    hover,
                    handler,
                    cx,
                )
            });
            let audio = self
                .audio
                .zip(self.on_mute)
                .filter(|_| interactive)
                .map(|(audio, on_mute)| audio.row_button(self.id, icon_color, on_mute, cx));

            div()
                .id(("tab", raw_id))
                .when(interactive, |el| {
                    el.role(Role::Tab)
                        .aria_label(name)
                        .aria_selected(self.active)
                        .aria_position_in_set(self.position)
                        .aria_size_of_set(self.count)
                })
                .relative()
                .h(row_height)
                .w_full()
                .flex()
                .items_center()
                .pl(leading_pad)
                .rounded(radius)
                .text_color(text_color)
                .font_family(theme.typography.family.clone())
                .text_size(theme.scale_font(theme.typography.size))
                .when(self.active, |el| {
                    el.bg(theme.palette.tab_active)
                        .shadow(theme.control_shadows())
                })
                .when(interactive && !self.active, |el| {
                    el.child(HoverFill::new(hover, radius).when_some(close_link, HoverFill::link))
                })
                .when_some(self.on_hover, move |el, handler| {
                    el.on_hover(move |hovered, window, cx| {
                        let bounds = hover_cell.as_ref().and_then(|cell| *cell.borrow());
                        handler(*hovered, bounds, window, cx);
                    })
                })
                .when_some(self.on_drag_press, move |el, handler| {
                    el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        let (origin, w, h) = drag_cell
                            .as_ref()
                            .and_then(|cell| *cell.borrow())
                            .map_or_else(
                                || (event.position, 200.0, f32::from(row_height)),
                                |b| (b.origin, f32::from(b.size.width), f32::from(b.size.height)),
                            );
                        handler(None, event.position, origin, w, h, window, cx);
                    })
                })
                .when_some(self.on_middle_click, |el, handler| {
                    el.on_aux_click(middle_only(handler))
                })
                .when_some(self.on_context_menu, |el, handler| {
                    el.on_mouse_down(MouseButton::Right, handler)
                })
                .when_some(self.on_activate, |el, handler| el.on_click(handler))
                .children(bounds_probe)
                .children(container_marker)
                .children(reset_button)
                .child(
                    div()
                        .flex_none()
                        .w(theme.spacing.icon_size + theme.spacing.tab_icon_gap)
                        .when(has_reset, |icon| icon.mr(pinned_reset::TRAILING))
                        .opacity(content_opacity)
                        .child(favicon),
                )
                .children(audio)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .when_some(self.rename.clone(), ParentElement::child)
                        .when(self.rename.is_none(), |title| {
                            title
                                .children(self.title_line.map(|(line, three_chars, four_chars)| {
                                    div()
                                        .relative()
                                        .top(pinned_reset::title_offset(hint_progress))
                                        .child(
                                            FadeText::new(
                                                line,
                                                text_color,
                                                title_size,
                                                title_height,
                                                three_chars,
                                                four_chars,
                                            )
                                            .opacity(content_opacity),
                                        )
                                }))
                                .children(pinned_reset::hint(hint_progress))
                        })
                        .children(detail.map(|detail| {
                            div()
                                .h(detail_height)
                                .truncate()
                                .text_size(detail_size)
                                .line_height(detail_height)
                                .opacity(ROW_DETAIL_OPACITY * content_opacity)
                                .child(detail)
                        })),
                )
                .children(status_icon)
                .child(close_wrap)
        };
        // The list clips, so the rectangle stays inside the row.
        let row = match self.focus {
            Some(focus) => FocusStop::new(row, radius)
                .inset()
                .handle(focus)
                .into_any_element(),
            None => row.into_any_element(),
        };

        let gap = if horizontal {
            px(0.0)
        } else {
            theme.spacing.tab_gap
        };
        div()
            .relative()
            .id((if interactive { "tab-slot" } else { "tab-exit" }, raw_id))
            .h(row_height + gap)
            .pb(gap)
            .child(row)
            .children(guides)
    }
}

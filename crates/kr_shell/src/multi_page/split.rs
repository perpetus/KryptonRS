//! WinUI split selection and pane-layout controls.

use std::{rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    App, Context, Div, FocusHandle, ImageSource, KeyDownEvent, Pixels, RenderImage, Role,
    SharedString, Stateful, UniformListScrollHandle, WeakEntity, Window, div, img, px,
    uniform_list,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    model::multi_page::split::MAX_SPLIT_MEMBERS,
    presentation::multi_page::{
        SPLIT_LAYOUT_CHOICES, SplitChooserCandidates, SplitLayoutChoice,
        present_split_layout_preview,
    },
    state::multi_page_state::SplitChooserState,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Theme,
    tokens::{multi_page::dialog, search::OVERLAY, tabs::SPLIT_VIEW},
};

use crate::chrome::hidden_popups;
use crate::{
    ShellHost, ShellSession,
    chrome::{
        content_dialog::{DialogLook, DialogPresence, dialog_button, dialog_commands},
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
};

use super::{PageView, dismiss};

#[derive(Clone)]
struct Page {
    id: TabId,
    title: SharedString,
    icon: Option<Arc<RenderImage>>,
}

#[derive(Default)]
struct Rows {
    candidates: SplitChooserCandidates,
    titles: Vec<Page>,
}

pub(super) struct Split {
    pub(super) session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    armed: bool,
    _activation: Option<gpui::Subscription>,
    state: Option<SplitChooserState>,
    rows: Rows,
    rtl: bool,
    snaps: bool,
    presence: Option<DialogPresence>,
    list: FocusHandle,
    tile_focus: [FocusHandle; SPLIT_LAYOUT_CHOICES.len()],
    primary: FocusHandle,
    cancel: FocusHandle,
    cursor: Option<TabId>,
    scroll: UniformListScrollHandle,
}

impl Split {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        modal: bool,
        window: &mut Window,
        cx: &Context<PageView>,
    ) -> Self {
        let activation = (!modal).then(|| {
            cx.observe_window_activation(window, |view, window, cx| {
                let PageView::Options(view) = view else {
                    return;
                };
                if window.is_window_active() {
                    view.armed = true;
                } else if std::mem::take(&mut view.armed) {
                    let session = view.session.clone();
                    let serial = view.serial();
                    cx.defer(move |cx| dismiss(&session, serial, cx));
                }
            })
        });
        Self {
            session,
            host,
            armed: false,
            _activation: activation,
            state: None,
            rows: Rows::default(),
            rtl: false,
            snaps: false,
            presence: modal.then(|| DialogPresence::new(window)),
            list: cx.focus_handle().tab_stop(true),
            tile_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            primary: cx.focus_handle().tab_stop(true),
            cancel: cx.focus_handle().tab_stop(true),
            cursor: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub(super) fn serial(&self) -> u64 {
        self.state.map_or(0, |s| s.serial)
    }

    pub(super) fn sync(&mut self, cx: &App) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let session = session.read(cx);
        let store = session.store();
        let pages = store.multi_page();
        let Some(state) = pages.chooser().copied() else {
            return;
        };
        let snaps = session.browser().multi_page_capabilities().snap_layouts;
        self.rtl = store.window().right_to_left;
        self.snaps = snaps;
        let rows = &mut self.rows;
        rows.rebuild(session, snaps);
        if self.state.is_none_or(|old| old.serial != state.serial)
            || self
                .cursor
                .is_none_or(|cursor| !rows.titles.iter().any(|page| page.id == cursor))
        {
            self.cursor = state.selected().next();
        }
        self.state = Some(state);
    }

    pub(super) fn enter(&mut self, modal: bool, window: &mut Window, cx: &mut App) {
        if modal {
            let theme = self.theme(cx);
            if let Some(presence) = &mut self.presence {
                presence.enter(window, theme, cx);
            }
            window.focus(&self.list, cx);
        } else if let Some((focus, _)) =
            self.tile_focus
                .iter()
                .zip(SPLIT_LAYOUT_CHOICES)
                .find(|(_, choice)| {
                    self.state
                        .is_some_and(|state| choice.layout == state.layout)
                })
        {
            window.focus(focus, cx);
        }
    }

    pub(super) fn retire(&mut self, window: &Window, cx: &mut Context<PageView>) -> bool {
        let theme = self.theme(cx).clone();
        self.presence.as_mut().is_some_and(|presence| {
            presence.leave(
                window,
                &theme,
                |window, cx| hidden_popups::hide(window, cx),
                cx,
            )
        })
    }

    fn theme<'a>(&self, cx: &'a App) -> &'a Theme {
        self.session
            .upgrade()
            .map_or_else(|| cx.theme(), |s| s.read(cx).resolved_theme(cx))
    }

    pub(super) fn dialog(&mut self, window: &Window, cx: &Context<PageView>) -> impl IntoElement {
        let theme = self.theme(cx);
        let look = DialogLook::new(theme);
        let enabled = self.state.is_some_and(|s| s.selected().count() >= 2);
        let selected = self.state.map_or([None; MAX_SPLIT_MEMBERS], selection);
        let title = t!("split-chooser-title");
        let viewport = window.viewport_size();
        let width = (SPLIT_VIEW.chooser_width + 2.0 * (dialog::PADDING + look.stroke_width()))
            .min(viewport.width);
        let keys = Self::key_handler(cx);
        let list = self.list(selected, theme, cx);
        let gap = theme.spacing.section_gap;
        let card = look
            .card(viewport, theme)
            .w(width)
            .child(
                look.body("split-dialog-body", title.clone()).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(gap)
                        .when(self.snaps, |body| {
                            body.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(SPLIT_VIEW.snap_gap)
                                    .child(t!("split-snap-layouts"))
                                    .child(self.tiles(false, theme)),
                            )
                        })
                        .child(list),
                ),
            )
            .child(
                dialog_commands()
                    .child(self.action(true, enabled, theme))
                    .child(self.action(false, true, theme)),
            );
        let (opacity, card) = if let Some(presence) = &mut self.presence {
            presence.render(card, theme, window, cx)
        } else {
            (1.0, card.into_any_element())
        };
        div()
            .id("split-dialog")
            .role(Role::Dialog)
            .aria_label(title)
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.typography.family.clone())
            .text_size(theme.typography.size)
            .text_color(theme.palette.text)
            .on_key_down(keys)
            .child(look.smoke(opacity))
            .child(card)
    }

    pub(super) fn options(&self, max_height: Pixels, cx: &App) -> Div {
        let theme = self.theme(cx);
        let border = if theme.system.high_contrast {
            theme.palette.text
        } else {
            theme.search.border
        };
        let background = if theme.system.high_contrast {
            theme.palette.overlay
        } else {
            theme.search.background
        };
        let key_handler = self.options_key_handler();
        div()
            .size_full()
            .flex()
            .flex_col()
            .max_h(max_height)
            .rounded(theme.resolve_radius(theme.radii.overlay))
            .border(OVERLAY.border_width)
            .border_color(border)
            .bg(background)
            .font_family(theme.typography.family.clone())
            .text_color(theme.palette.text)
            .child(
                div()
                    .id("split-options")
                    .role(Role::Dialog)
                    .aria_label(t!("split-snap-layouts"))
                    .on_key_down(key_handler)
                    .overflow_y_scroll()
                    .p(SPLIT_VIEW.options_padding)
                    .flex()
                    .flex_col()
                    .gap(SPLIT_VIEW.snap_gap)
                    .child(self.tiles(true, theme))
                    .children(self.selected_pages().map(|page| {
                        div()
                            .id(("split-option-page", page.id.get()))
                            .flex()
                            .items_center()
                            .gap(SPLIT_VIEW.member_gap)
                            .h(SPLIT_VIEW.options_page_height)
                            .child(favicon(page.icon.clone(), theme.spacing.icon_size))
                            .child(
                                div()
                                    .max_w(SPLIT_VIEW.options_title_width)
                                    .truncate()
                                    .text_size(theme.typography.size_small)
                                    .child(page.title.clone()),
                            )
                    })),
            )
    }

    fn selected_pages(&self) -> impl Iterator<Item = &Page> {
        self.state
            .iter()
            .flat_map(SplitChooserState::selected)
            .filter_map(|id| self.rows.titles.iter().find(|page| page.id == id))
    }

    fn tiles(&self, options: bool, theme: &Theme) -> Div {
        let columns = if options {
            SPLIT_VIEW.options_columns
        } else {
            SPLIT_VIEW.snap_columns
        };
        let count = if self.snaps {
            SPLIT_LAYOUT_CHOICES.len()
        } else {
            SPLIT_LAYOUT_CHOICES
                .iter()
                .take_while(|choice| !choice.layout.is_snap())
                .count()
        };
        let choices = SPLIT_LAYOUT_CHOICES
            .iter()
            .zip(&self.tile_focus)
            .take(count);
        let mut result = div().w_full().flex().flex_col().gap(SPLIT_VIEW.snap_gap);
        let mut row = div().flex().w_full().gap(SPLIT_VIEW.snap_gap);
        for (index, (&choice, focus)) in choices.enumerate() {
            row = row.child(self.tile(choice, focus, theme));
            if (index + 1) % columns == 0 {
                result = result.child(row);
                row = div().flex().w_full().gap(SPLIT_VIEW.snap_gap);
            }
        }
        if count % columns == 0 {
            result
        } else {
            result.child(row.children((count % columns..columns).map(|_| div().flex_1().min_w_0())))
        }
    }

    fn tile(&self, choice: SplitLayoutChoice, focus: &FocusHandle, theme: &Theme) -> Stateful<Div> {
        let text = kr_i18n::text(choice.label.fluent_id());
        let id = gpui::ElementId::from(("split-layout", choice.layout as usize));
        let tooltip_id = id.clone();
        let tooltip_host = Rc::clone(&self.host);
        let preview = present_split_layout_preview(
            choice,
            Rect {
                x: 0.0,
                y: 0.0,
                width: f32::from(SPLIT_VIEW.snap_preview_width),
                height: f32::from(SPLIT_VIEW.snap_preview_height),
            },
            f32::from(SPLIT_VIEW.snap_gap),
            self.rtl,
        );
        let active = self
            .state
            .is_some_and(|state| state.layout == choice.layout);
        let session = self.session.clone();
        let serial = self.serial();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(text.clone())
            .on_hover(move |hovered, window, cx| {
                if *hovered {
                    tooltip_hover(
                        tooltip_id.clone(),
                        text.clone(),
                        Rc::clone(&tooltip_host),
                        window,
                        cx,
                    );
                } else {
                    tooltip_leave(&tooltip_id, cx);
                }
            })
            .aria_selected(active)
            .track_focus(focus)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .p(SPLIT_VIEW.snap_tile_padding)
            .rounded(theme.resolve_radius(theme.radii.button))
            .when(active, |tile| tile.bg(theme.search_selected))
            .hover(|style| style.bg(theme.palette.button_hover))
            .active(|style| style.bg(theme.palette.button_pressed))
            .focus_visible(|style| style.border_color(theme.accent))
            .child(
                div()
                    .relative()
                    .w(SPLIT_VIEW.snap_preview_width)
                    .h(SPLIT_VIEW.snap_preview_height)
                    .children(preview.panes().iter().zip(self.pane_images()).map(
                        |(pane, icon)| {
                            div()
                                .absolute()
                                .left(px(pane.x))
                                .top(px(pane.y))
                                .w(px(pane.width))
                                .h(px(pane.height))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(theme.resolve_radius(SPLIT_VIEW.snap_pane_radius))
                                .border(SPLIT_VIEW.snap_pane_stroke)
                                .border_color(theme.search.text)
                                .bg(theme.palette.pill)
                                .child(favicon(icon, SPLIT_VIEW.member_icon_size))
                        },
                    )),
            )
            .on_click(move |_, _, cx| {
                tooltip_dismiss(cx);
                let session = session.clone();
                cx.defer(move |cx| {
                    drop(
                        session
                            .update(cx, |s, cx| s.choose_split_layout(serial, choice.layout, cx)),
                    );
                });
            })
    }

    fn pane_images(&self) -> impl Iterator<Item = Option<Arc<RenderImage>>> + '_ {
        self.selected_pages()
            .map(|page| page.icon.clone())
            .chain(std::iter::repeat(None))
    }

    fn list(
        &self,
        selected: [Option<TabId>; MAX_SPLIT_MEMBERS],
        theme: &Theme,
        cx: &Context<PageView>,
    ) -> impl IntoElement {
        let rows = &self.rows;
        let session = self.session.clone();
        let serial = self.serial();
        let high_contrast = theme.system.high_contrast;
        let dark = theme.appearance == kr_ui::Appearance::Dark;
        let (background, alternate, stroke, check_fill, check_ink) = if high_contrast {
            (
                theme.search_selected,
                theme.search_selected,
                theme.palette.text,
                theme.palette.overlay,
                theme.palette.text,
            )
        } else if dark {
            (
                dialog::ROW_FILL_DARK,
                dialog::ROW_ALT_DARK,
                dialog::CHECK_STROKE_DARK,
                dialog::CHECK_FILL_DARK,
                dialog::ACCENT_INK_DARK,
            )
        } else {
            (
                dialog::ROW_FILL_LIGHT,
                dialog::ROW_ALT_LIGHT,
                dialog::CHECK_STROKE_LIGHT,
                dialog::CHECK_FILL_LIGHT,
                dialog::ACCENT_INK_LIGHT,
            )
        };
        let accent = theme.accent;
        let text = theme.palette.text;
        let radius = theme.corner(|corners| corners.row, dialog::ROW_RADIUS);
        let check_radius = theme.corner(|corners| corners.small, dialog::CHECK_RADIUS);
        let icon_size = SPLIT_VIEW.member_icon_size;
        let rtl = self.rtl;
        let view_entity = cx.weak_entity();
        let cursor = self.cursor;
        let focus = self.list.clone();
        let count = rows.titles.len();
        let height = rows
            .titles
            .iter()
            .take(8)
            .fold(px(0.0), |height, _| height + SPLIT_VIEW.chooser_row_height);
        div()
            .id("split-candidate-list")
            .role(Role::ListBox)
            .track_focus(&self.list)
            .child(
                uniform_list(
                    "split-candidates",
                    count,
                    cx.processor(move |view, range: std::ops::Range<usize>, window, _| {
                        let Some(split) = view.split() else {
                            return Vec::new();
                        };
                        split
                            .rows
                            .titles
                            .get(range.clone())
                            .into_iter()
                            .flatten()
                            .zip(range)
                            .map(|(row, index)| {
                                let picked = selected.contains(&Some(row.id));
                                let id = row.id;
                                let session = session.clone();
                                let focus = focus.clone();
                                let view = view_entity.clone();
                                let focused = cursor == Some(id) && focus.is_focused(window);
                                div()
                                    .id(("split-candidate", id.get()))
                                    .role(Role::ListBoxOption)
                                    .aria_label(row.title.clone())
                                    .aria_selected(picked)
                                    .aria_position_in_set(index.saturating_add(1))
                                    .aria_size_of_set(count)
                                    .w_full()
                                    .h(SPLIT_VIEW.chooser_row_height)
                                    .px(dialog::ROW_MARGIN_INLINE)
                                    .py(dialog::ROW_MARGIN_BLOCK)
                                    .child(
                                        div()
                                            .id("split-row-fill")
                                            .w_full()
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .gap(dialog::ROW_GAP)
                                            .px(dialog::CHECK_INDENT - dialog::ROW_MARGIN_INLINE)
                                            .when(rtl, Styled::flex_row_reverse)
                                            .rounded(radius)
                                            .border_1()
                                            .border_color(if focused {
                                                text
                                            } else {
                                                gpui::Rgba::default()
                                            })
                                            .when(picked, |row| row.bg(background))
                                            .hover(|style| {
                                                style.bg(if picked {
                                                    alternate
                                                } else {
                                                    background
                                                })
                                            })
                                            .active(|style| {
                                                style.bg(if picked {
                                                    background
                                                } else {
                                                    alternate
                                                })
                                            })
                                            .child(
                                                div()
                                                    .size(dialog::CHECK_SIZE)
                                                    .flex_none()
                                                    .rounded(check_radius)
                                                    .border_1()
                                                    .border_color(if picked {
                                                        accent
                                                    } else {
                                                        stroke
                                                    })
                                                    .bg(if picked { accent } else { check_fill })
                                                    .when(picked, |check| {
                                                        check
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                kr_ui::IconView::new(
                                                                    kr_ui::Icon::Role(
                                                                        kr_ui::IconRole::Check,
                                                                    ),
                                                                )
                                                                .size(icon_size)
                                                                .color(check_ink),
                                                            )
                                                    }),
                                            )
                                            .child(
                                                div().min_w_0().truncate().child(row.title.clone()),
                                            ),
                                    )
                                    .on_click(move |_, window, cx| {
                                        window.focus(&focus, cx);
                                        let session = session.clone();
                                        let view = view.clone();
                                        cx.defer(move |cx| {
                                            drop(view.update(cx, |view, cx| {
                                                if let PageView::Dialog(view) = view
                                                    && view.serial() == serial
                                                {
                                                    view.cursor = Some(id);
                                                    cx.notify();
                                                }
                                            }));
                                            drop(session.update(cx, |s, cx| {
                                                s.toggle_split_candidate(serial, id, cx);
                                            }));
                                        });
                                    })
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .h(height.min(SPLIT_VIEW.chooser_height))
                .w_full(),
            )
    }

    fn action(&self, primary: bool, enabled: bool, theme: &Theme) -> impl IntoElement {
        let (id, label, focus) = if primary {
            ("split-create", t!("split-create"), &self.primary)
        } else {
            ("split-cancel", t!("workspace-cancel"), &self.cancel)
        };
        let session = self.session.clone();
        let serial = self.serial();
        dialog_button(id, label, primary, enabled, theme).when(enabled, |button| {
            button
                .track_focus(focus)
                .on_click(move |_, _, cx| invoke(&session, serial, primary, cx))
        })
    }

    fn key_handler(
        cx: &Context<PageView>,
    ) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let PageView::Dialog(view) = view else {
                return;
            };
            let key = event.keystroke.key.as_str();
            if view.list.is_focused(window) {
                let rows = &view.rows.titles;
                let index = view
                    .cursor
                    .and_then(|id| rows.iter().position(|row| row.id == id))
                    .unwrap_or(0);
                let next = match key {
                    "down" => Some(index.saturating_add(1).min(rows.len().saturating_sub(1))),
                    "up" => Some(index.saturating_sub(1)),
                    "home" => Some(0),
                    "end" => Some(rows.len().saturating_sub(1)),
                    _ => None,
                };
                if let Some((index, row)) = next.and_then(|i| rows.get(i).map(|row| (i, row))) {
                    view.cursor = Some(row.id);
                    view.scroll
                        .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if key == "space"
                    && let Some(id) = view.cursor
                {
                    let session = view.session.clone();
                    let serial = view.serial();
                    cx.defer(move |cx| {
                        drop(session.update(cx, |s, cx| s.toggle_split_candidate(serial, id, cx)));
                    });
                    cx.stop_propagation();
                    return;
                }
            }
            let default = !view.cancel.is_focused(window)
                && !view.primary.is_focused(window)
                && !view.tile_focus.iter().any(|focus| focus.is_focused(window));
            if key == "enter" && default {
                invoke(&view.session, view.serial(), true, cx);
                cx.stop_propagation();
            } else {
                route_key(event, window, cx, &view.session, view.serial());
            }
        })
    }

    fn options_key_handler(&self) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        let session = self.session.clone();
        let serial = self.serial();
        move |event, window, cx| route_key(event, window, cx, &session, serial)
    }
}

impl Rows {
    fn rebuild(&mut self, session: &ShellSession, snaps: bool) {
        let store = session.store();
        let tabs = store.tabs();
        let pages = store.multi_page();
        self.candidates
            .rebuild(tabs, pages, store.workspaces().active());
        let Some(view) = self.candidates.present(pages, snaps) else {
            return;
        };
        self.titles.clear();
        let selected = selection(*view.state);
        self.titles
            .extend(view.candidate_ids().iter().filter_map(|&id| {
                let tab = tabs.find(id)?;
                let icon = if selected.contains(&Some(id)) {
                    tab.favicon.and_then(|image| session.resolve_image(image))
                } else {
                    None
                };
                Some(Page {
                    id,
                    title: Arc::clone(&tab.title).into(),
                    icon,
                })
            }));
    }
}

fn selection(state: SplitChooserState) -> [Option<TabId>; MAX_SPLIT_MEMBERS] {
    let mut selected = [None; MAX_SPLIT_MEMBERS];
    for (slot, id) in selected.iter_mut().zip(state.selected()) {
        *slot = Some(id);
    }
    selected
}

fn favicon(icon: Option<Arc<RenderImage>>, size: Pixels) -> Div {
    div()
        .w(size)
        .h(size)
        .flex_none()
        .when_some(icon, |div, icon| {
            div.child(img(ImageSource::Render(icon)).size_full())
        })
}

fn invoke(session: &WeakEntity<ShellSession>, serial: u64, primary: bool, cx: &mut App) {
    let session = session.clone();
    cx.defer(move |cx| {
        if primary {
            drop(session.update(cx, |s, cx| s.accept_split_chooser(serial, cx)));
        } else {
            dismiss(&session, serial, cx);
        }
    });
}

fn route_key(
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
    session: &WeakEntity<ShellSession>,
    serial: u64,
) {
    match event.keystroke.key.as_str() {
        "escape" => invoke(session, serial, false, cx),
        "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
        "tab" => window.focus_next(cx),
        _ => return,
    }
    cx.stop_propagation();
}

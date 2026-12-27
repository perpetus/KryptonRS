//! Download progress badge, hover shelf and browser commands.

mod arrival;
mod badge;
mod motion;
mod row;

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, IntoElement, Pixels, Render,
    Subscription, Task, WeakEntity, Window, WindowHandle, WindowTextSystem, canvas, div, px, size,
};
use kr_core::{
    core::color::Color,
    presentation::library::{
        downloads::present_download_stack,
        palette::{LibraryPalette, library_palette},
    },
};
use kr_ui::popup_card::{DropdownFrame, open_dropdown, render_dropdown};
use kr_ui::{ActiveTheme as _, SpriteIcon, color::rgba_to_u8, tokens::library::DOWNLOAD_STACK};

use self::{
    badge::DownloadBadge,
    motion::{ShelfClip, ShelfEntries},
    row::DownloadEntry,
};
use crate::{
    ShellSession,
    chrome::{
        dropdown::{attach_dropdown_backdrop, content_limit, menu_material},
        popup_backdrop::PopupBackdropHandle,
    },
    session::DirtySignal,
};

pub(crate) fn colors(session: &ShellSession, cx: &App) -> LibraryPalette {
    let theme = session.store().window().theme;
    let [r, g, b, a] = rgba_to_u8(cx.theme().palette.text);
    library_palette(theme.accent, theme.dark, Color::from_argb(a, r, g, b))
}

pub(crate) struct DownloadShelf {
    session: WeakEntity<ShellSession>,
    button_hover: bool,
    list_hover: bool,
    sidebar_open: bool,
    sidebar_motion: Option<ShelfClip>,
    entries: ShelfEntries,
    popup: Option<WindowHandle<DownloadPopup>>,
    hidden_popup: Option<WindowHandle<DownloadPopup>>,
    popup_opening: bool,
    close: Option<Task<()>>,
    file_drag: Option<gpui::ExternalFileDragCancel>,
    _update: Subscription,
    arrival: arrival::FlightState,
    sidebar_button: Rc<Cell<Bounds<Pixels>>>,
    toolbar_button: Rc<Cell<Bounds<Pixels>>>,
}

impl DownloadShelf {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            button_hover: false,
            list_hover: false,
            sidebar_open: false,
            sidebar_motion: None,
            entries: ShelfEntries::default(),
            popup: None,
            hidden_popup: None,
            popup_opening: false,
            close: None,
            file_drag: None,
            _update: cx.observe(signal, |shelf, _, cx| shelf.catalog_changed(cx)),
            arrival: arrival::FlightState::default(),
            sidebar_button: Rc::default(),
            toolbar_button: Rc::default(),
        }
    }

    pub(crate) const fn sidebar_open(&self) -> bool {
        self.sidebar_open
    }

    fn catalog_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_arrival(cx);
        let eligible = self.session.upgrade().is_some_and(|session| {
            let session = session.read(cx);
            session.presented()
                && present_download_stack(session.store().library())
                    .rows()
                    .next()
                    .is_some()
                && (self.sidebar_open
                    || (!session.store().library().open
                        && !session.store().command_bar().open
                        && session.layout().toolbar_visible))
        });
        if eligible {
            let theme = cx.theme();
            let open = self.sidebar_open || self.popup.is_some() || self.popup_opening;
            if let Some(session) = self.session.upgrade() {
                let stack = present_download_stack(session.read(cx).store().library());
                if self.sidebar_open {
                    self.retarget_clip(self.covered(cx), cx);
                }
                self.entries.sync(
                    stack.rows().map(|row| row.value.id),
                    Instant::now(),
                    theme,
                    open && theme.animations_enabled(cx),
                );
            }
        } else {
            self.hide(cx);
        }
        if let Some(popup) = self.popup {
            cx.defer(move |cx| {
                let _refreshed = popup.update(cx, |_, _, cx| cx.notify());
            });
        }
        cx.notify();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the hover carries the parent window's anchor, scale and text system"
    )]
    fn hover_button(
        &mut self,
        hovering: bool,
        anchor: Bounds<Pixels>,
        parent: AnyWindowHandle,
        scale: f32,
        text: &WindowTextSystem,
        sidebar: bool,
        cx: &mut Context<Self>,
    ) {
        self.button_hover = hovering;
        if !hovering {
            self.schedule_close(cx);
            return;
        }
        self.close = None;
        if self.sidebar_open || self.popup.is_some() || self.popup_opening {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        let catalog = model.store().library();
        let current = present_download_stack(catalog);
        let count = current.rows().count();
        if count == 0
            || !model.presented()
            || model.menu().is_some()
            || if sidebar {
                !model.layout().sidebar_visible && !model.layout().sidebar_overlays
            } else {
                catalog.open || model.store().command_bar().open || !model.layout().toolbar_visible
            }
        {
            return;
        }
        let browser = Rc::clone(model.browser());
        let theme = cx.theme();
        let now = Instant::now();
        self.entries
            .sync(current.rows().map(|row| row.value.id), now, theme, false);
        self.entries
            .start(true, now, theme, theme.animations_enabled(cx));
        if sidebar {
            self.set_sidebar_open(true, cx);
        } else {
            let shelf = cx.weak_entity();
            let popup_session = self.session.clone();
            // The dropdown's natural width is its widest complete row.
            let limit = content_limit(model.window_state().client, cx);
            let t = DOWNLOAD_STACK;
            let width = current
                .rows()
                .map(|row| row::natural_width(&row, text, cx))
                .fold(px(0.0), Pixels::max)
                .min(limit.width);
            let height = (t.entry_height * count as f32 + t.entry_gap * (count - 1) as f32)
                .min(limit.height);
            let frame = DropdownFrame::new(size(width, height), scale, cx);
            self.remove_hidden_popup(cx);
            self.popup_opening = true;
            let open = open_dropdown(parent, anchor, frame, false, cx, move |window, cx| {
                let material = popup_session
                    .upgrade()
                    .map(|session| menu_material(session.read(cx)));
                let backdrop = material
                    .and_then(|material| attach_dropdown_backdrop(window, frame, material, cx));
                cx.new(|_| DownloadPopup {
                    shelf,
                    frame,
                    backdrop,
                    material: material
                        .unwrap_or(kr_core::model::appearance::MenuMaterialKind::Default),
                })
            });
            cx.spawn(async move |shelf, cx| {
                let result = open.await;
                let _registered = shelf.update(cx, |shelf, cx| {
                    let wanted = std::mem::take(&mut shelf.popup_opening);
                    match result {
                        Ok(popup) if wanted => {
                            shelf.popup = Some(popup);
                            // The pointer may be gone already. The popup is on
                            // screen by now, so it leaves like any other.
                            shelf.schedule_close(cx);
                        }
                        Ok(popup) => {
                            let _closed = popup.update(cx, |_, window, _| window.remove_window());
                        }
                        Err(error) => log::warn!("chrome: unable to open downloads: {error}"),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.defer(move |cx| browser.refresh_downloads(cx));
        cx.notify();
    }

    fn schedule_close(&mut self, cx: &Context<Self>) {
        if self.button_hover || self.list_hover || self.file_drag.is_some() || self.close.is_some()
        {
            return;
        }
        self.close = Some(cx.spawn(async |shelf, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(
                    DOWNLOAD_STACK.close_delay_ms / 1000.0,
                ))
                .await;
            let _closed = shelf.update(cx, |shelf, cx| {
                shelf.close = None;
                if !shelf.button_hover && !shelf.list_hover && shelf.file_drag.is_none() {
                    shelf.close_after_hover(cx);
                }
            });
        }));
    }

    fn close_after_hover(&mut self, cx: &mut Context<Self>) {
        if !self.sidebar_open {
            self.retire_dropdown(cx);
            return;
        }
        self.set_sidebar_open(false, cx);
        cx.notify();
    }

    fn retire_dropdown(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.take() else {
            return;
        };
        let direction = self.session.upgrade().and_then(|session| {
            let session = session.read(cx);
            session
                .presented()
                .then_some(session.store().window().right_to_left)
        });
        self.entries = ShelfEntries::default();
        self.hidden_popup = Some(popup);
        cx.defer(move |cx| {
            let _closed = popup.update(cx, |view, window, cx| {
                window.hide_anchored_popup();
                if let Some(rtl) = direction {
                    crate::chrome::anchored_exit::play(
                        window,
                        view.frame.card_bounds(),
                        rtl,
                        view.material,
                        view.backdrop.as_deref(),
                        cx,
                    );
                }
            });
        });
        cx.notify();
    }

    fn remove_hidden_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = self.hidden_popup.take() {
            cx.defer(move |cx| {
                let _removed = popup.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    fn set_sidebar_open(&mut self, open: bool, cx: &App) {
        let covered = if open { self.covered(cx) } else { Pixels::ZERO };
        self.retarget_clip(covered, cx);
        self.sidebar_open = open;
        let theme = cx.theme();
        let now = Instant::now();
        if !open {
            self.entries
                .start(false, now, theme, theme.animations_enabled(cx));
        }
    }

    fn retarget_clip(&mut self, to: Pixels, cx: &App) {
        let theme = cx.theme();
        if !theme.animations_enabled(cx) {
            self.sidebar_motion = None;
            return;
        }
        if self.sidebar_motion.is_some_and(|motion| motion.to == to) {
            return;
        }
        let now = Instant::now();
        let from = self
            .sidebar_motion
            .map_or(Pixels::ZERO, |motion| motion.sample(theme, now).0);
        self.sidebar_motion = Some(ShelfClip {
            started: now,
            from,
            to,
        });
    }

    fn covered(&self, cx: &App) -> Pixels {
        let Some(session) = self.session.upgrade() else {
            return Pixels::ZERO;
        };
        let session = session.read(cx);
        let count = present_download_stack(session.store().library())
            .rows()
            .count();
        if count == 0 || !session.presented() {
            return Pixels::ZERO;
        }
        let count = f32::from(u8::try_from(count).unwrap_or_default());
        let t = DOWNLOAD_STACK;
        let media_spacer = session
            .media_deck()
            .read(cx)
            .sidebar_reserved_height(&session.layout());
        (t.padding_top + t.entry_height * count + t.entry_gap * (count - 1.0)
            - media_spacer
            - t.mask_overshoot)
            .max(Pixels::ZERO)
    }

    /// Bottom inset shared by painting and hit testing of sidebar list.
    pub(crate) fn sidebar_clip(&self, cx: &App) -> (Pixels, bool) {
        let theme = cx.theme();
        if let Some(motion) = self.sidebar_motion.filter(|_| theme.animations_enabled(cx)) {
            motion.sample(theme, Instant::now())
        } else if self.sidebar_open {
            (self.covered(cx), false)
        } else {
            (Pixels::ZERO, false)
        }
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.remove_hidden_popup(cx);
        if let Some(drag) = self.file_drag.take() {
            drag.cancel();
        }
        let changed = self.sidebar_open || self.sidebar_motion.is_some() || self.popup.is_some();
        self.sidebar_motion = None;
        self.entries = ShelfEntries::default();
        self.sidebar_open = false;
        self.popup_opening = false;
        self.list_hover = false;
        self.close = None;
        if let Some(popup) = self.popup.take() {
            cx.defer(move |cx| {
                let _removed = popup.update(cx, |_, window, _| window.remove_window());
            });
        }
        if changed {
            cx.notify();
        }
    }

    fn begin_file_drag(&mut self, cancel: gpui::ExternalFileDragCancel) {
        self.close = None;
        self.file_drag = Some(cancel);
    }

    fn finish_file_drag(&mut self, cx: &Context<Self>) {
        self.file_drag = None;
        self.schedule_close(cx);
    }
}

impl Render for DownloadShelf {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).layout().sidebar_icon_only);
        let now = Instant::now();
        let animated = cx.theme().animations_enabled(cx) && self.entries.running(now);
        if animated {
            window.request_animation_frame();
        }
        div()
            .overflow_hidden()
            .when(self.sidebar_open || animated, |el| {
                el.child(render_list(
                    &self.session,
                    cx.weak_entity(),
                    ListMode {
                        sidebar: true,
                        compact,
                        interactive: self.sidebar_open,
                        motion: animated.then_some(self.entries),
                        now,
                    },
                    cx,
                ))
            })
    }
}

struct DownloadPopup {
    shelf: WeakEntity<DownloadShelf>,
    frame: DropdownFrame,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    material: kr_core::model::appearance::MenuMaterialKind,
}

impl Render for DownloadPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.shelf.upgrade().map(|shelf| {
            let data = shelf.read(cx);
            let now = Instant::now();
            let animated = cx.theme().animations_enabled(cx) && data.entries.running(now);
            if animated {
                window.request_animation_frame();
            }
            render_list(
                &data.session,
                self.shelf.clone(),
                ListMode {
                    sidebar: false,
                    compact: false,
                    interactive: true,
                    motion: animated.then_some(data.entries),
                    now,
                },
                cx,
            )
        });
        render_dropdown(
            self.frame,
            self.backdrop
                .as_deref()
                .is_some_and(|handle| handle.expects_backdrop(cx)),
            div().size_full().children(list),
            window,
            cx,
        )
    }
}

#[derive(Clone, Copy)]
struct ListMode {
    sidebar: bool,
    compact: bool,
    interactive: bool,
    motion: Option<ShelfEntries>,
    now: Instant,
}

fn render_list(
    session: &WeakEntity<ShellSession>,
    shelf: WeakEntity<DownloadShelf>,
    mode: ListMode,
    cx: &App,
) -> AnyElement {
    let Some(entity) = session.upgrade() else {
        return div().into_any_element();
    };
    let model = entity.read(cx);
    let rows = present_download_stack(model.store().library());
    let palette = colors(model, cx);
    div()
        .id("download-stack")
        .flex()
        .flex_col()
        .w_full()
        .when(mode.sidebar, |el| el.pt(DOWNLOAD_STACK.padding_top))
        .gap(DOWNLOAD_STACK.entry_gap)
        .when(mode.interactive, |el| {
            el.on_hover(move |hovered, _, cx| {
                let Some(shelf) = shelf.upgrade() else {
                    return;
                };
                shelf.update(cx, |shelf, cx| {
                    shelf.list_hover = *hovered;
                    if *hovered {
                        shelf.close = None;
                    } else {
                        shelf.schedule_close(cx);
                    }
                });
            })
        })
        .children(rows.rows().map(|row| {
            let element = DownloadEntry::new(
                row,
                model,
                session.clone(),
                palette,
                mode.sidebar,
                mode.compact,
            )
            .interactive(mode.interactive);
            if let Some(pose) = mode
                .motion
                .and_then(|motion| motion.sample(row.value.id, mode.now))
            {
                gpui::transformed(element, pose).into_any_element()
            } else {
                element.into_any_element()
            }
        }))
        .into_any_element()
}

/// Captures the Library button anchor and layers its pending badge.
pub(crate) fn library_button_chrome(
    model: &ShellSession,
    sprite: Entity<SpriteIcon>,
    sidebar: bool,
    cx: &App,
) -> (
    AnyElement,
    impl Fn(&bool, &mut Window, &mut App) + 'static + use<>,
) {
    let shelf = model.download_shelf();
    let stack = present_download_stack(model.store().library());
    let state = shelf.read(cx);
    let anchor = Rc::clone(if sidebar {
        &state.sidebar_button
    } else {
        &state.toolbar_button
    });
    let hover_anchor = Rc::clone(&anchor);
    let badge = (stack.downloading && !state.sidebar_open && state.popup.is_none()).then(|| {
        let t = DOWNLOAD_STACK;
        div()
            .absolute()
            .left(t.button_badge_x)
            .top(t.button_badge_y)
            .child(DownloadBadge {
                progress: Some(stack.progress),
                completion: None,
                picture: None,
                palette: colors(model, cx),
                compact: true,
                scale: t.button_badge_scale,
            })
    });
    let visual = div()
        .relative()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(sprite)
        .child(
            canvas(move |bounds, _, _| anchor.set(bounds), |_, (), _, _| {})
                .absolute()
                .inset_0(),
        )
        .children(badge)
        .into_any_element();
    let on_hover = move |hovered: &bool, window: &mut Window, cx: &mut App| {
        let hovered = *hovered;
        let parent = window.window_handle();
        let scale = window.scale_factor();
        let text = Rc::clone(window.text_system());
        let anchor = hover_anchor.get();
        let shelf = shelf.clone();
        cx.defer(move |cx| {
            shelf.update(cx, |shelf, cx| {
                shelf.hover_button(hovered, anchor, parent, scale, &text, sidebar, cx);
            });
        });
    };
    (visual, on_hover)
}

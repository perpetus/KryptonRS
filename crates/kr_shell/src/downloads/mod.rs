//! Download progress badge, hover shelf and browser commands.

mod arrival;
mod badge;
mod row;

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, IntoElement, Pixels, Render,
    Subscription, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, canvas, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::color::Color,
    presentation::library::{
        downloads::present_download_stack,
        palette::{LibraryPalette, library_palette},
    },
};
use kr_ui::{ActiveTheme as _, SpriteIcon, color::rgba_to_u8, tokens::library::DOWNLOAD_STACK};

use self::{badge::DownloadBadge, row::DownloadEntry};
use crate::{ShellSession, session::DirtySignal};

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
    popup: Option<WindowHandle<DownloadPopup>>,
    popup_opening: bool,
    close: Option<Task<()>>,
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
            popup: None,
            popup_opening: false,
            close: None,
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
        if !eligible {
            self.hide(cx);
        }
        if let Some(popup) = self.popup {
            cx.defer(move |cx| {
                let _refreshed = popup.update(cx, |_, _, cx| cx.notify());
            });
        }
        cx.notify();
    }

    fn hover_button(
        &mut self,
        hovering: bool,
        anchor: Bounds<Pixels>,
        parent: AnyWindowHandle,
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
        if sidebar {
            self.sidebar_open = true;
        } else {
            let shelf = cx.weak_entity();
            let width = kr_ui::tokens::library::MEDIA_CONTROLS
                .dropdown_width
                .min(px(model.layout().toolbar.width.max(0.0)));
            let t = DOWNLOAD_STACK;
            let height = t.padding_top + (t.entry_height + t.entry_gap) * count as f32;
            self.popup_opening = true;
            let open = open_dropdown(parent, anchor, size(width, height), cx, move |_, cx| {
                cx.new(|_| DownloadPopup { shelf })
            });
            cx.spawn(async move |shelf, cx| {
                let result = open.await;
                let _registered = shelf.update(cx, |shelf, cx| {
                    shelf.popup_opening = false;
                    match result {
                        Ok(popup) if shelf.button_hover => shelf.popup = Some(popup),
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
        if self.button_hover || self.list_hover || self.close.is_some() {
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
                if !shelf.button_hover && !shelf.list_hover {
                    shelf.hide(cx);
                }
            });
        }));
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        let changed = self.sidebar_open || self.popup.is_some();
        self.sidebar_open = false;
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
}

impl Render for DownloadShelf {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self
            .session
            .upgrade()
            .is_some_and(|s| s.read(cx).layout().sidebar_icon_only);
        div().when(self.sidebar_open, |el| {
            el.child(render_list(
                &self.session,
                cx.weak_entity(),
                true,
                compact,
                cx,
            ))
        })
    }
}

struct DownloadPopup {
    shelf: WeakEntity<DownloadShelf>,
}

impl Render for DownloadPopup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let list = self.shelf.upgrade().map(|shelf| {
            render_list(
                &shelf.read(cx).session,
                self.shelf.clone(),
                false,
                false,
                cx,
            )
        });
        div()
            .size_full()
            .overflow_hidden()
            .bg(theme.palette.overlay)
            .rounded(theme.resolve_radius(theme.radii.button))
            .children(list)
    }
}

fn render_list(
    session: &WeakEntity<ShellSession>,
    shelf: WeakEntity<DownloadShelf>,
    sidebar: bool,
    compact: bool,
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
        .pt(DOWNLOAD_STACK.padding_top)
        .gap(DOWNLOAD_STACK.entry_gap)
        .on_hover(move |hovered, _, cx| {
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
        .children(
            rows.rows().map(|row| {
                DownloadEntry::new(row, model, session.clone(), palette, sidebar, compact)
            }),
        )
        .into_any_element()
}

/// Keeps interactive hover cards on a non-activating native owner window.
pub(crate) fn open_dropdown<V: 'static + Render>(
    parent: AnyWindowHandle,
    anchor_rect: Bounds<Pixels>,
    extent: gpui::Size<Pixels>,
    cx: &mut App,
    create: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<gpui::Result<WindowHandle<V>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            extent,
        ))),
        titlebar: None,
        focus: false,
        kind: WindowKind::AnchoredPopup(PopupOptions {
            parent,
            anchor_rect,
            anchor: PopupAnchor::BottomRight,
            gravity: PopupGravity::BottomLeft,
            constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::FLIP_Y,
            offset: point(px(0.0), px(0.0)),
            grab: false,
        }),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    cx.open_window(options, create)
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
        let anchor = hover_anchor.get();
        let shelf = shelf.clone();
        cx.defer(move |cx| {
            shelf.update(cx, |shelf, cx| {
                shelf.hover_button(hovered, anchor, parent, sidebar, cx);
            });
        });
    };
    (visual, on_hover)
}

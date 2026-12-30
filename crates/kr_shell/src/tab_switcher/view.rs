//! Ctrl+Tab switcher popup view (`tab_switcher.cpp:32-259`).

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    Context, FocusHandle, ImageSource, IntoElement, KeyDownEvent, ObjectFit, Render, SharedString,
    SubtreeTransform, WeakEntity, Window, div, img, px,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    model::{appearance::MenuMaterialKind, glass::GlassRole, tab_switcher::TAB_SWITCHER_PAGE_SIZE},
    presentation::tab_switcher::{TabSwitcherMetrics, present_tab_switcher},
};
use kr_ui::{
    ActiveTheme as _,
    tokens::{
        motion::{SWITCHER_ENTRANCE_MS, SWITCHER_SELECTION_MS, SWITCHER_SELECTION_SCALE, curves},
        tabs::TAB_SWITCHER,
    },
};

use crate::{
    Browser, ShellSession,
    chrome::{
        content_fade::ContentFade,
        popup_backdrop::{
            PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
        },
    },
};

struct CardSnapshot {
    id: TabId,
    index: usize,
    title: SharedString,
    favicon: Option<std::sync::Arc<gpui::RenderImage>>,
    thumbnail: Option<std::sync::Arc<gpui::RenderImage>>,
    sleeping: bool,
    selected: bool,
    selection: Option<SelectionFade>,
}

#[derive(Clone, Copy)]
struct SelectionFade {
    from: f32,
    started: Instant,
    duration: Duration,
}

impl CardSnapshot {
    fn selection(&self, now: Instant, motion: bool) -> f32 {
        let target = f32::from(u8::from(self.selected));
        if motion && let Some(fade) = self.selection {
            let elapsed = now.saturating_duration_since(fade.started);
            if elapsed < fade.duration {
                let progress = curves::SWITCHER_SELECTION
                    .evaluate(elapsed.as_secs_f32() / fade.duration.as_secs_f32());
                return fade.from + (target - fade.from) * progress;
            }
        }
        target
    }
}

/// Full-page overlay showing one horizontal row of up to 5 Ctrl+Tab cards.
pub(super) struct TabSwitcherView {
    session: WeakEntity<ShellSession>,
    _browser: Rc<dyn Browser>,
    focus: FocusHandle,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    page_rect: Rect,
    metrics: TabSwitcherMetrics,
    cards: Vec<CardSnapshot>,
    display_index: usize,
    total: usize,
    columns: usize,
    entry: ContentFade,
    entry_generation: u64,
}

impl TabSwitcherView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        page_rect: Rect,
        metrics: TabSwitcherMetrics,
        allow_close: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.on_window_should_close(cx, move |_, _| allow_close.get());
        let scale = window.scale_factor();
        let spec = backdrop_spec(page_rect, scale, cx);
        let backdrop = attach_popup_backdrop(window, spec, cx);
        if let Some(handle) = backdrop.as_ref() {
            let weak = cx.entity().downgrade();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            }));
        }
        let mut this = Self {
            session,
            _browser: browser,
            focus,
            backdrop,
            page_rect,
            metrics,
            cards: Vec::with_capacity(TAB_SWITCHER_PAGE_SIZE),
            display_index: 1,
            total: 0,
            columns: metrics.columns,
            entry: ContentFade::new(window),
            entry_generation: 0,
        };
        this.sync_from_session(page_rect, metrics, window, cx);
        window.focus(&this.focus, cx);
        this
    }

    pub(super) fn prepare_shown(&mut self, window: &Window, cx: &Context<Self>) {
        self.entry_generation = self.entry_generation.wrapping_add(1);
        self.entry.start_for(window, SWITCHER_ENTRANCE_MS, cx);
    }

    pub(super) fn prepare_hidden(&mut self, window: &Window) {
        self.entry.stop(window);
        self.cards.clear();
    }

    pub(super) fn sync_from_session(
        &mut self,
        page_rect: Rect,
        metrics: TabSwitcherMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.page_rect = page_rect;
        self.metrics = metrics;
        self.columns = metrics.columns;
        if let Some(handle) = self.backdrop.as_ref() {
            handle.set_content_rect(
                content_rect_px(page_rect, window.scale_factor()),
                window.scale_factor(),
            );
        }
        let Some(session_entity) = self.session.upgrade() else {
            self.cards.clear();
            return;
        };
        let guard = session_entity.read(cx);
        let store = guard.store();
        let page = present_tab_switcher(
            store.tab_switcher(),
            store.tabs(),
            store.settings().appearance().flags,
        );
        self.total = page.total;
        self.display_index = if page.total == 0 {
            0
        } else {
            page.first + page.selected + 1
        };
        let now = Instant::now();
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        let duration = theme.duration(SWITCHER_SELECTION_MS);
        let mut previous_cards = self.cards.iter();
        let previous: [_; TAB_SWITCHER_PAGE_SIZE] = std::array::from_fn(|_| {
            previous_cards.next().map(|card| {
                (
                    card.id,
                    card.selected,
                    card.selection,
                    card.selection(now, animate),
                )
            })
        });
        self.cards.clear();
        for (slot, entry) in page.items().iter().enumerate() {
            let Some(item) = entry else {
                continue;
            };
            let selected = slot == page.selected;
            let prior = previous.iter().flatten().find(|(id, ..)| *id == item.tab);
            let selection = if !animate || duration.is_zero() {
                None
            } else if let Some((_, was_selected, animation, sample)) = prior {
                if *was_selected == selected {
                    *animation
                } else {
                    Some(SelectionFade {
                        from: *sample,
                        started: now,
                        duration,
                    })
                }
            } else if selected && previous.iter().any(Option::is_some) {
                Some(SelectionFade {
                    from: 0.0,
                    started: now,
                    duration,
                })
            } else {
                None
            };
            self.cards.push(CardSnapshot {
                id: item.tab,
                index: page.first + slot,
                title: SharedString::from(item.title.to_owned()),
                favicon: item.favicon.and_then(|id| guard.resolve_image(id)),
                thumbnail: item.thumbnail.and_then(|id| guard.resolve_image(id)),
                sleeping: item.sleeping,
                selected,
                selection,
            });
        }
        cx.notify();
    }

    fn accept(&self, index: Option<usize>, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            session_entity.update(cx, |session, cx| {
                session.accept_tab_switcher(index, cx);
            });
        });
    }

    fn dismiss(&self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            session_entity.update(cx, |session, cx| {
                session.dismiss_tab_switcher(cx);
            });
        });
    }

    fn move_selection(&self, delta: i32, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            session_entity.update(cx, |session, cx| {
                let _handled = session.move_tab_switcher(delta, cx);
            });
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if key == "escape" || key == "f6" {
            self.dismiss(cx);
            cx.stop_propagation();
            return;
        }
        if key == "enter" {
            self.accept(None, cx);
            cx.stop_propagation();
            return;
        }
        if key == "tab" && mods.control && !mods.alt {
            let delta = if mods.shift { -1 } else { 1 };
            self.move_selection(delta, cx);
            cx.stop_propagation();
            return;
        }
        let delta = match key {
            "left" => Some(-1),
            "right" => Some(1),
            "up" => Some(-i32::try_from(self.columns.max(1)).unwrap_or(i32::MAX)),
            "down" => Some(i32::try_from(self.columns.max(1)).unwrap_or(i32::MAX)),
            _ => None,
        };
        if let Some(delta) = delta {
            self.move_selection(delta, cx);
            cx.stop_propagation();
        }
    }
}

impl Render for TabSwitcherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.entry.settle_if_disabled(window, cx);
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let expects_backdrop = !high_contrast
            && self
                .backdrop
                .as_ref()
                .is_some_and(|handle| handle.expects_backdrop(cx));
        let overlay_bg = if expects_backdrop {
            gpui::transparent_black().into()
        } else {
            theme.palette.overlay
        };
        let font_family = theme.typography.family.clone();
        let heading_size = theme.scale_font(theme.typography.size_workspace);
        let title_size = theme.scale_font(theme.typography.size);
        let hint_size = theme.scale_font(theme.typography.size_small);
        let text_color = theme.palette.text;
        let muted_color = theme.palette.text_muted;
        let thumbnail_bg = theme.palette.page_background;
        let selected_border = theme.palette.favorite_active_border;
        let heading_text = format!(
            "{} · {} / {}",
            kr_i18n::t!("tabs-tab-switcher"),
            self.display_index,
            self.total
        );
        let hint_text = kr_i18n::t!("tabs-tab-switcher-hint");
        let aria_name = kr_i18n::t!("tabs-tab-switcher");
        let surface_width = px(self.metrics.bounds.width.max(1.0));
        let image_height = px(self.metrics.image_height.max(1.0));

        let now = Instant::now();
        let animate = theme.animations_enabled(cx);
        if animate
            && self.cards.iter().any(|card| {
                card.selection
                    .is_some_and(|fade| now.saturating_duration_since(fade.started) < fade.duration)
            })
        {
            window.request_animation_frame();
        }

        let cards = self.cards.iter().map(|card| {
            let index = card.index;
            let selection = card.selection(now, animate);
            let border = kr_ui::color::with_opacity(selected_border, selection);
            let placeholder = if card.sleeping {
                kr_i18n::t!("tab-preview-tab-sleeping")
            } else {
                kr_i18n::t!("tab-preview-preview-unavailable")
            };
            let favicon = card.favicon.clone();
            let thumbnail = card.thumbnail.clone();

            let element = div()
                .id(("tab-switcher-card", card.id.get()))
                .role(gpui::Role::Button)
                .aria_label(card.title.clone())
                .aria_selected(card.selected)
                .flex_1()
                .min_w(px(0.0))
                .p(TAB_SWITCHER.card_padding)
                .rounded(
                    cx.theme()
                        .corner(|corners| corners.card, TAB_SWITCHER.card_radius),
                )
                .border(TAB_SWITCHER.border_width)
                .border_color(border)
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(TAB_SWITCHER.card_padding)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.accept(Some(index), cx);
                }))
                .child(
                    div()
                        .h(TAB_SWITCHER.title_height)
                        .flex()
                        .items_center()
                        .gap(TAB_SWITCHER.card_padding)
                        .when_some(favicon, |el, icon| {
                            el.child(
                                img(ImageSource::Render(icon))
                                    .w(TAB_SWITCHER.icon_size)
                                    .h(TAB_SWITCHER.icon_size)
                                    .flex_shrink_0(),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(title_size)
                                .text_color(text_color)
                                .child(card.title.clone()),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(image_height)
                        .rounded(
                            cx.theme()
                                .corner(|corners| corners.card, TAB_SWITCHER.card_radius),
                        )
                        .overflow_hidden()
                        .bg(thumbnail_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|el| {
                            if let Some(image) = thumbnail {
                                el.child(
                                    img(ImageSource::Render(image))
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                            } else {
                                el.child(
                                    div()
                                        .p(TAB_SWITCHER.card_padding)
                                        .text_size(title_size)
                                        .text_color(muted_color)
                                        .child(placeholder),
                                )
                            }
                        }),
                );
            if animate && selection > 0.0 {
                gpui::transformed(
                    element,
                    SubtreeTransform {
                        scale: 1.0 + selection * SWITCHER_SELECTION_SCALE,
                        ..SubtreeTransform::default()
                    },
                )
                .into_any_element()
            } else {
                element.into_any_element()
            }
        });

        let surface = div()
            .id("tab-switcher-surface")
            .role(gpui::Role::Dialog)
            .aria_label(aria_name)
            .w(surface_width)
            .p(TAB_SWITCHER.padding)
            .rounded(
                cx.theme()
                    .corner(|corners| corners.dialog, TAB_SWITCHER.radius),
            )
            .shadow(cx.theme().surface_shadows(Vec::new()))
            .flex()
            .flex_col()
            .gap(TAB_SWITCHER.header_gap)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .text_size(heading_size)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(text_color)
                    .child(heading_text),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(TAB_SWITCHER.gap)
                    .children(cards),
            )
            .child(
                div()
                    .text_size(hint_size)
                    .text_color(muted_color)
                    .child(hint_text),
            );

        div()
            .id("tab-switcher-overlay")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .font_family(font_family)
            .on_click(cx.listener(|this, _, _, cx| {
                this.dismiss(cx);
            }))
            .child(self.entry.wrap(surface, self.entry_generation))
    }
}

fn content_rect_px(rect: Rect, scale: f32) -> PopupBackdropRectPx {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "scaled overlay bounds fit i32 pixels"
    )]
    PopupBackdropRectPx {
        x_px: 0,
        y_px: 0,
        width_px: (rect.width * s).round().max(1.0) as i32,
        height_px: (rect.height * s).round().max(1.0) as i32,
    }
}

fn backdrop_spec(rect: Rect, scale: f32, cx: &gpui::App) -> PopupBackdropSpec {
    PopupBackdropSpec {
        material: MenuMaterialKind::AcrylicThin,
        glass: GlassRole::Switcher,
        corner_radius_dip: f32::from(
            cx.theme()
                .corner(|corners| corners.dialog, TAB_SWITCHER.radius),
        ),
        border_thickness_dip: 0.0,
        content_rect: content_rect_px(rect, scale),
    }
}

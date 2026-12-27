//! Passive tab hover card view (`tab_hover_card.cpp:176-331`).

use std::{cell::Cell, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    App, Context, ImageSource, ObjectFit, Pixels, Render, RenderImage, Rgba, SharedString,
    WeakEntity, Window, canvas, div, img, px,
};
use kr_core::{
    model::ui_text::tab_preview::TabPreviewText,
    presentation::{
        tab_preview::{
            PreviewMemoryAmount, PreviewMemoryLine, PreviewStatus, TabPreviewTheme,
            present_tab_preview, resolve_tab_preview_colors,
        },
        theme::present_theme,
    },
};
use kr_ui::{ActiveTheme as _, Icon, IconRole, IconView, tokens::tabs::TAB_HOVER};

use crate::{
    ShellSession,
    chrome::backdrop::{core_color_to_rgba, rgba_to_core_color},
};

const CONTAINER_DOT_SIZE: Pixels = px(8.0);

struct PreviewSnapshot {
    title: SharedString,
    domain: SharedString,
    /// The name and color of the container the tab is open in.
    container: Option<(SharedString, Rgba)>,
    favicon: Option<Arc<RenderImage>>,
    thumbnail: Option<Arc<RenderImage>>,
    show_image: bool,
    memory: SharedString,
    status: SharedString,
}

/// Passive display-only tab hover card rendered inside a click-through
/// `WindowKind::AnchoredPopup`.
pub(super) struct TabPreviewView {
    session: WeakEntity<ShellSession>,
    card_width: f32,
    thumbnail_height: f32,
    last_request_id: u32,
    fade_start: Option<Instant>,
    fade_running: bool,
    snapshot: Option<PreviewSnapshot>,
    measured_height: std::rc::Rc<Cell<f32>>,
    on_measure: Option<MeasureHandler>,
}

type MeasureHandler = std::rc::Rc<dyn Fn(f32, &mut App)>;

impl TabPreviewView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        card_width: f32,
        thumbnail_height: f32,
        allow_close: std::rc::Rc<Cell<bool>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.on_window_should_close(cx, move |_, _| allow_close.get());
        let mut this = Self {
            session,
            card_width,
            thumbnail_height,
            last_request_id: 0,
            fade_start: None,
            fade_running: false,
            snapshot: None,
            measured_height: std::rc::Rc::default(),
            on_measure: None,
        };
        this.sync_from_session(card_width, thumbnail_height, cx);
        this
    }

    pub(super) fn on_measure(&mut self, handler: impl Fn(f32, &mut App) + 'static) {
        self.on_measure = Some(std::rc::Rc::new(handler));
    }

    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.last_request_id = 0;
        self.fade_start = None;
        self.fade_running = false;
        cx.notify();
    }

    pub(super) fn play_exit(&self, window: &Window, cx: &App) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let session = session.read(cx);
        if session.presented() {
            crate::chrome::anchored_exit::play(
                window,
                gpui::Bounds::new(gpui::Point::default(), window.viewport_size()),
                session.store().window().right_to_left,
                kr_core::model::appearance::MenuMaterialKind::Solid,
                None,
                cx,
            );
        }
    }

    pub(super) fn sync_from_session(
        &mut self,
        card_width: f32,
        thumbnail_height: f32,
        cx: &mut Context<Self>,
    ) {
        self.card_width = card_width;
        self.thumbnail_height = thumbnail_height;
        let Some(session_entity) = self.session.upgrade() else {
            self.snapshot = None;
            return;
        };
        let guard = session_entity.read(cx);
        let store = guard.store();
        let Some(preview) = present_tab_preview(
            store.tab_preview(),
            store.tabs(),
            store.settings().appearance().flags,
        ) else {
            self.snapshot = None;
            self.fade_start = None;
            self.fade_running = false;
            cx.notify();
            return;
        };
        // Match `tab_preview_surface.cpp:98-99`: play `ContentFade` (`motion.fast_ms`)
        // when switching tabs on an already-open preview surface.
        let request_changed =
            self.last_request_id != 0 && self.last_request_id != preview.request_id;
        self.last_request_id = preview.request_id;
        if request_changed && cx.theme().animations_enabled(cx) {
            self.fade_start = Some(Instant::now());
            self.fade_running = true;
        } else if request_changed {
            self.fade_start = None;
            self.fade_running = false;
        }
        let memory = match preview.memory_line {
            PreviewMemoryLine::Hidden => String::new(),
            PreviewMemoryLine::Provided(text) => text.to_owned(),
            PreviewMemoryLine::Localized => {
                format_memory(preview.memory_label, preview.memory_amount)
            }
        };
        let status = match preview.status {
            PreviewStatus::Provided(text) => text.to_owned(),
            PreviewStatus::Localized(parts) => format_status(parts),
        };
        let container = store
            .containers()
            .tab_container(preview.tab)
            .filter(|container| !container.name.is_empty())
            .map(|container| {
                (
                    SharedString::from(container.name.clone()),
                    core_color_to_rgba(container.color),
                )
            });
        self.snapshot = Some(PreviewSnapshot {
            title: SharedString::from(preview.title.to_owned()),
            domain: SharedString::from(preview.domain.to_owned()),
            container,
            favicon: preview.favicon.and_then(|id| guard.resolve_image(id)),
            thumbnail: preview.thumbnail.and_then(|id| guard.resolve_image(id)),
            show_image: preview.show_image,
            memory: SharedString::from(memory),
            status: SharedString::from(status),
        });
        cx.notify();
    }
    fn fade_opacity(&mut self, window: &Window, cx: &Context<Self>) -> f32 {
        if !self.fade_running {
            return 1.0;
        }
        let Some(start) = self.fade_start else {
            self.fade_running = false;
            return 1.0;
        };
        let duration = cx.theme().duration(cx.theme().motion.fast_ms);
        if duration.is_zero() {
            self.fade_running = false;
            return 1.0;
        }
        let progress = (start.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
        if progress >= 1.0 {
            self.fade_running = false;
            return 1.0;
        }
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            drop(weak.update(cx, |this, cx| {
                if this.fade_running {
                    cx.notify();
                }
            }));
        });
        progress
    }
}

impl Render for TabPreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity = self.fade_opacity(window, cx);
        let Some(snap) = self.snapshot.as_ref() else {
            return div().id("tab-preview-empty").size_full().into_any_element();
        };
        let gradient_start = self.session.upgrade().map_or_else(
            || rgba_to_core_color(cx.theme().palette.gradient_base),
            |session| {
                let guard = session.read(cx);
                let store = guard.store();
                let theme = present_theme(
                    store.window(),
                    store.settings().appearance(),
                    store.workspaces(),
                    guard.active_workspace_theme(),
                );
                theme.gradient_start
            },
        );

        let theme = cx.theme();
        let colors = resolve_tab_preview_colors(TabPreviewTheme {
            dark: theme.appearance == kr_ui::Appearance::Dark,
            high_contrast: theme.system.high_contrast,
            gradient_start,
            gradient_base: rgba_to_core_color(theme.palette.gradient_base),
            overlay: rgba_to_core_color(theme.palette.overlay),
            overlay_border: rgba_to_core_color(theme.palette.overlay_border),
            page_background: rgba_to_core_color(theme.palette.page_background),
        });
        let bg = core_color_to_rgba(colors.background);
        let border = core_color_to_rgba(colors.border);
        let thumb_bg = if snap.thumbnail.is_some() {
            core_color_to_rgba(colors.thumbnail)
        } else {
            bg
        };
        let high_contrast = theme.system.high_contrast;
        let text_color = theme.palette.text;
        let muted_color = theme.palette.text_muted;
        let footer_bg = theme.palette.overlay;
        let font_family = theme.typography.family.clone();
        let title_size = theme.scale_font(TAB_HOVER.title_size);
        let detail_size = theme.scale_font(TAB_HOVER.detail_size);
        let favicon_size = theme.spacing.icon_size;
        let has_footer = !snap.memory.is_empty() || !snap.status.is_empty();
        let measured_height = self.measured_height.clone();

        // The card keeps its content height inside the popup window so the
        // measurement below reports the content, not the window it sizes.
        let card = div()
            .id("tab-hover-card")
            .flex_none()
            .role(gpui::Role::Tooltip)
            .aria_label(snap.title.clone())
            .w(px(self.card_width.max(1.0)))
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(bg)
            .shadow(theme.surface_shadows(Vec::new()))
            .border(TAB_HOVER.border_width)
            .border_color(border)
            .rounded(
                cx.theme()
                    .corner(|corners| corners.popover, TAB_HOVER.radius),
            )
            .opacity(opacity)
            .font_family(font_family)
            .child(
                div()
                    .p(TAB_HOVER.padding)
                    .flex()
                    .flex_col()
                    .gap(TAB_HOVER.title_gap)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.spacing.tab_icon_gap)
                            .when_some(snap.favicon.clone(), |el, icon| {
                                el.child(
                                    img(ImageSource::Render(icon))
                                        .w(favicon_size)
                                        .h(favicon_size)
                                        .flex_shrink_0(),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_size(title_size)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(text_color)
                                    .child(snap.title.clone()),
                            ),
                    )
                    .when(!snap.domain.is_empty(), |el| {
                        el.child(
                            div()
                                .truncate()
                                .text_size(detail_size)
                                .text_color(muted_color)
                                .child(snap.domain.clone()),
                        )
                    })
                    .when_some(snap.container.clone(), |el, (name, color)| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(TAB_HOVER.status_gap)
                                .child(
                                    div()
                                        .flex_none()
                                        .size(CONTAINER_DOT_SIZE)
                                        .rounded_full()
                                        .bg(if high_contrast { text_color } else { color }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .text_size(detail_size)
                                        .text_color(text_color)
                                        .child(name),
                                ),
                        )
                    }),
            )
            .when(snap.show_image, |el| {
                el.child(
                    div()
                        .w_full()
                        .h(px(self.thumbnail_height.max(1.0)))
                        .bg(thumb_bg)
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|viewport| {
                            if let Some(image) = snap.thumbnail.clone() {
                                viewport.child(
                                    img(ImageSource::Render(image))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                )
                            } else {
                                viewport.child(
                                    IconView::new(Icon::Role(IconRole::Globe))
                                        .size(TAB_HOVER.placeholder_icon_size)
                                        .color(text_color),
                                )
                            }
                        }),
                )
            })
            .when(has_footer, |el| {
                el.child(
                    div()
                        .px(TAB_HOVER.footer_padding_inline)
                        .py(TAB_HOVER.footer_padding_block)
                        .bg(footer_bg)
                        .flex()
                        .flex_col()
                        .gap(TAB_HOVER.status_gap)
                        .when(!snap.memory.is_empty(), |footer| {
                            footer.child(
                                div()
                                    .text_size(detail_size)
                                    .text_color(muted_color)
                                    .child(snap.memory.clone()),
                            )
                        })
                        .when(!snap.status.is_empty(), |footer| {
                            footer.child(
                                div()
                                    .text_size(detail_size)
                                    .text_color(muted_color)
                                    .child(snap.status.clone()),
                            )
                        }),
                )
            })
            .when_some(self.on_measure.clone(), |el, handler| {
                el.child(
                    canvas(
                        move |bounds, window, _| {
                            let height = f32::from(bounds.size.height)
                                + 2.0 * f32::from(TAB_HOVER.border_width);
                            if measured_height.replace(height).to_bits() != height.to_bits() {
                                window.on_next_frame(move |_, cx| {
                                    cx.defer(move |cx| handler(height, cx));
                                });
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(card)
            .into_any_element()
    }
}

fn format_memory(label: TabPreviewText, amount: PreviewMemoryAmount) -> String {
    let label = text_for(label);
    let value = match amount {
        PreviewMemoryAmount::Unavailable => {
            return kr_i18n::t!("tab-preview-memory-unavailable").to_string();
        }
        PreviewMemoryAmount::Bytes(bytes) => {
            let unit = kr_i18n::t!("tab-preview-memory-bytes");
            let formatted = bytes.to_string();
            kr_i18n::t!("tab-preview-memory-value", amount = formatted, unit = &unit).to_string()
        }
        PreviewMemoryAmount::Scaled { amount, unit } => {
            let formatted = format!("{amount:.1}");
            let unit = text_for(unit);
            kr_i18n::t!("tab-preview-memory-value", amount = formatted, unit = &unit).to_string()
        }
    };
    kr_i18n::t!(
        "tab-preview-memory-with-label",
        label = label,
        value = value
    )
    .to_string()
}

fn format_status(parts: [Option<TabPreviewText>; 7]) -> String {
    let sep = kr_i18n::t!("tab-preview-status-separator");
    let mut out = String::new();
    for part in parts.into_iter().flatten() {
        if !out.is_empty() {
            out.push_str(&sep);
        }
        out.push_str(&text_for(part));
    }
    out
}

fn text_for(key: TabPreviewText) -> String {
    match key {
        TabPreviewText::MemoryUsage => kr_i18n::t!("tab-preview-memory-usage"),
        TabPreviewText::MemoryEstimated => kr_i18n::t!("tab-preview-memory-estimated"),
        TabPreviewText::MemoryUnavailable => kr_i18n::t!("tab-preview-memory-unavailable"),
        TabPreviewText::MemoryValue => kr_i18n::t!("tab-preview-memory-value"),
        TabPreviewText::MemoryWithLabel => kr_i18n::t!("tab-preview-memory-with-label"),
        TabPreviewText::StatusSeparator => kr_i18n::t!("tab-preview-status-separator"),
        TabPreviewText::PreviewUnavailable => kr_i18n::t!("tab-preview-preview-unavailable"),
        TabPreviewText::PagePreview => kr_i18n::t!("tab-preview-page-preview"),
        TabPreviewText::Bytes => kr_i18n::t!("tab-preview-memory-bytes"),
        TabPreviewText::Kilobytes => kr_i18n::t!("tab-preview-memory-kilobytes"),
        TabPreviewText::Megabytes => kr_i18n::t!("tab-preview-memory-megabytes"),
        TabPreviewText::Gigabytes => kr_i18n::t!("tab-preview-memory-gigabytes"),
        TabPreviewText::Terabytes => kr_i18n::t!("tab-preview-memory-terabytes"),
        TabPreviewText::Petabytes => kr_i18n::t!("tab-preview-memory-petabytes"),
        TabPreviewText::Exabytes => kr_i18n::t!("tab-preview-memory-exabytes"),
        TabPreviewText::PreviewSample => kr_i18n::t!("tab-preview-preview-sample"),
        TabPreviewText::Sleeping => kr_i18n::t!("tab-preview-tab-sleeping"),
        TabPreviewText::TabCrashed => kr_i18n::t!("tab-preview-tab-crashed"),
        TabPreviewText::TabLoading => kr_i18n::t!("tab-preview-tab-loading"),
        TabPreviewText::PlayingAudio => kr_i18n::t!("tab-preview-playing-audio"),
        TabPreviewText::AudioMuted => kr_i18n::t!("tab-preview-audio-muted"),
        TabPreviewText::Recording => kr_i18n::t!("tab-preview-tab-recording"),
        TabPreviewText::Capturing => kr_i18n::t!("tab-preview-tab-capturing"),
        TabPreviewText::TabIconEditor => kr_i18n::t!("tab-preview-tab-icon-editor"),
    }
    .to_string()
}

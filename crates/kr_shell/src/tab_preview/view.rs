//! Passive tab hover card view (`tab_hover_card.cpp:176-331`).
//!
//! On the way to another tab the card shows both tabs, the last one's text
//! fading out over the next one's.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    App, Context, Div, FontWeight, ImageSource, ObjectFit, Pixels, Point, Render, Rgba,
    SharedString, WeakEntity, Window, canvas, div, img, px,
};
use kr_core::presentation::{
    tab_preview::{TabPreviewTheme, resolve_tab_preview_colors},
    theme::present_theme,
};
use kr_ui::{ActiveTheme as _, Icon, IconRole, IconView, tokens::tabs::TAB_HOVER};

use crate::{
    ShellSession,
    chrome::backdrop::{core_color_to_rgba, rgba_to_core_color},
};

use super::{
    motion::CardMotion,
    picture::{Picture, PictureFade, PictureTiming},
    snapshot::PreviewSnapshot,
};

const CONTAINER_DOT_SIZE: Pixels = px(8.0);

/// How the card's window is on screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// It is hidden and about to be shown.
    Hidden,
    /// It moves, and the card in it moves along.
    Moving,
    /// It stays where it is.
    Ready,
}

/// Size and place of the card in its window.
#[derive(Clone, Copy)]
pub(super) struct CardGeometry {
    pub(super) place: Point<Pixels>,
    pub(super) width: f32,
    pub(super) thumbnail_height: f32,
}

/// The tab that the card comes from.
struct LastTab {
    snapshot: PreviewSnapshot,
    /// Its picture, unless the next tab's fades in over it.
    picture: Option<Picture>,
    height: f32,
}

/// Passive display-only tab hover card rendered inside a click-through
/// `WindowKind::AnchoredPopup`.
pub(super) struct TabPreviewView {
    session: WeakEntity<ShellSession>,
    card_width: f32,
    thumbnail_height: f32,
    snapshot: Option<PreviewSnapshot>,
    last: Option<LastTab>,
    picture: PictureFade,
    motion: CardMotion,
    /// The height of the card with what it shows now, at rest.
    measured_height: Rc<Cell<f32>>,
    on_measure: Option<MeasureHandler>,
}

type MeasureHandler = Rc<dyn Fn(f32, &mut App)>;

impl TabPreviewView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        card: CardGeometry,
        allow_close: Rc<Cell<bool>>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Self {
        window.on_window_should_close(cx, move |_, _| allow_close.get());
        let mut this = Self {
            session,
            card_width: card.width,
            thumbnail_height: card.thumbnail_height,
            snapshot: None,
            last: None,
            picture: PictureFade::default(),
            motion: CardMotion::new(window),
            measured_height: Rc::default(),
            on_measure: None,
        };
        // The first frame measures the card, so it needs its content already.
        this.read_session(false, cx);
        this
    }

    pub(super) fn on_measure(&mut self, handler: impl Fn(f32, &mut App) + 'static) {
        self.on_measure = Some(Rc::new(handler));
    }

    /// Empties the card of a window that was hidden.
    pub(super) fn clear(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.last = None;
        self.picture = PictureFade::default();
        self.motion.park(window);
        cx.notify();
    }

    /// Shows what the session has now at the card's place, sliding there from
    /// another tab.
    pub(super) fn show(&mut self, card: CardGeometry, stage: Stage, cx: &mut Context<Self>) {
        self.card_width = card.width;
        self.thumbnail_height = card.thumbnail_height;
        let enter = duration(TAB_HOVER.enter_ms, cx);
        let slide = duration(TAB_HOVER.slide_ms, cx);
        let follows = self.read_session(stage == Stage::Ready && !slide.is_zero(), cx);
        match stage {
            Stage::Hidden => self.motion.appear(card.place, enter),
            Stage::Moving => self.motion.jump(card.place),
            Stage::Ready if follows => self.motion.follow(card.place, slide),
            Stage::Ready => self.motion.adjust(card.place),
        }
        self.motion.show(enter);
        cx.notify();
    }

    /// Fades the card out and returns how long the window has to stay.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) -> Duration {
        cx.notify();
        let fade = duration(TAB_HOVER.leave_ms, cx);
        self.motion.leave(fade)
    }

    /// Takes the session's preview and returns whether the card goes on to
    /// another tab, which it only does if it `slides`.
    fn read_session(&mut self, slides: bool, cx: &Context<Self>) -> bool {
        let Some(snapshot) = self
            .session
            .upgrade()
            .and_then(|session| PreviewSnapshot::read(session.read(cx)))
        else {
            self.snapshot = None;
            self.last = None;
            self.picture = PictureFade::default();
            return false;
        };
        let height = self.height(Instant::now());
        let old = self.snapshot.take();
        let another_tab = old.as_ref().is_some_and(|old| old.tab != snapshot.tab);
        let picture = if snapshot.show_image {
            self.picture.show(
                snapshot.thumbnail.clone(),
                another_tab,
                PictureTiming {
                    fade: duration(TAB_HOVER.picture_ms, cx),
                    wait: duration(TAB_HOVER.picture_wait_ms, cx),
                },
            );
            None
        } else {
            self.picture.take()
        };
        if another_tab {
            self.last = old.filter(|_| slides).map(|snapshot| LastTab {
                snapshot,
                picture,
                height,
            });
        }
        self.snapshot = Some(snapshot);
        another_tab && slides
    }

    /// The height of the card, on its way from the last tab's if there is one.
    fn height(&self, now: Instant) -> f32 {
        let height = self.measured_height.get();
        self.last.as_ref().map_or(height, |last| {
            last.height + (height - last.height) * self.motion.progress(now)
        })
    }
}

impl Render for TabPreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let (place, opacity) = self.motion.draw(window, now);
        let progress = self.motion.progress(now);
        if progress >= 1.0 {
            self.last = None;
        }
        if self.picture.advance(now) || self.last.is_some() {
            window.request_animation_frame();
        }
        let Some(snapshot) = self.snapshot.as_ref() else {
            return div().id("tab-preview-empty").size_full().into_any_element();
        };
        let style = CardStyle::new(&self.session, cx);
        let theme = cx.theme();
        let thumbnail_height = px(self.thumbnail_height.max(1.0));
        let measured_height = Rc::clone(&self.measured_height);
        // The next tab brings its picture along if the last one had none.
        let picture_opacity = match &self.last {
            Some(last) if !last.snapshot.show_image => progress,
            _ => 1.0,
        };

        // The content keeps its own height inside the card, so the measurement
        // below reports the content and not the card it sizes.
        let content = div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .child(style.header(snapshot).opacity(progress))
            .when(snapshot.show_image, |el| {
                el.child(
                    div()
                        .relative()
                        .w_full()
                        .h(thumbnail_height)
                        .overflow_hidden()
                        .opacity(picture_opacity)
                        .children(
                            self.picture
                                .layers(now)
                                .map(|(picture, opacity)| style.picture(picture).opacity(opacity)),
                        ),
                )
            })
            .when(snapshot.has_footer(), |el| {
                el.child(style.footer(snapshot).opacity(progress))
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
        let last = self.last.as_ref().map(|last| {
            let snapshot = &last.snapshot;
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .flex()
                .flex_col()
                .opacity(1.0 - progress)
                .child(style.header(snapshot))
                .when(snapshot.show_image, |el| {
                    el.child(
                        div()
                            .relative()
                            .w_full()
                            .h(thumbnail_height)
                            .overflow_hidden()
                            .children(last.picture.as_ref().map(|picture| style.picture(picture))),
                    )
                })
                .when(snapshot.has_footer(), |el| el.child(style.footer(snapshot)))
        });
        let height = last.is_some().then(|| px(self.height(now)));

        let card = div()
            .id("tab-hover-card")
            .role(gpui::Role::Tooltip)
            .aria_label(snapshot.title.clone())
            .absolute()
            .left(place.x)
            .top(place.y)
            .w(px(self.card_width.max(1.0)))
            .when_some(height, Styled::h)
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(style.background)
            .shadow(theme.surface_shadows(Vec::new()))
            .border(TAB_HOVER.border_width)
            .border_color(style.border)
            .rounded(theme.corner(|corners| corners.popover, TAB_HOVER.radius))
            .opacity(opacity)
            .font_family(theme.typography.family.clone())
            .child(content)
            .children(last);
        div().relative().size_full().child(card).into_any_element()
    }
}

/// The colors and sizes both tabs are drawn with.
struct CardStyle {
    background: Rgba,
    border: Rgba,
    picture: Rgba,
    footer: Rgba,
    text: Rgba,
    muted: Rgba,
    high_contrast: bool,
    title_size: Pixels,
    detail_size: Pixels,
    icon_size: Pixels,
    icon_gap: Pixels,
}

impl CardStyle {
    fn new(session: &WeakEntity<ShellSession>, cx: &App) -> Self {
        let theme = cx.theme();
        let gradient_start = session.upgrade().map_or_else(
            || rgba_to_core_color(theme.palette.gradient_base),
            |session| {
                let session = session.read(cx);
                let store = session.store();
                present_theme(
                    store.window(),
                    store.settings().appearance(),
                    store.workspaces(),
                    session.active_workspace_theme(),
                )
                .gradient_start
            },
        );
        let colors = resolve_tab_preview_colors(TabPreviewTheme {
            dark: theme.appearance == kr_ui::Appearance::Dark,
            high_contrast: theme.system.high_contrast,
            gradient_start,
            gradient_base: rgba_to_core_color(theme.palette.gradient_base),
            overlay: rgba_to_core_color(theme.palette.overlay),
            overlay_border: rgba_to_core_color(theme.palette.overlay_border),
            page_background: rgba_to_core_color(theme.palette.page_background),
        });
        Self {
            background: core_color_to_rgba(colors.background),
            border: core_color_to_rgba(colors.border),
            picture: core_color_to_rgba(colors.thumbnail),
            footer: theme.palette.overlay,
            text: theme.palette.text,
            muted: theme.palette.text_muted,
            high_contrast: theme.system.high_contrast,
            title_size: theme.scale_font(TAB_HOVER.title_size),
            detail_size: theme.scale_font(TAB_HOVER.detail_size),
            icon_size: theme.spacing.icon_size,
            icon_gap: theme.spacing.tab_icon_gap,
        }
    }

    fn header(&self, tab: &PreviewSnapshot) -> Div {
        div()
            .p(TAB_HOVER.padding)
            .flex()
            .flex_col()
            .gap(TAB_HOVER.title_gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.icon_gap)
                    .when_some(tab.favicon.clone(), |el, icon| {
                        el.child(
                            img(ImageSource::Render(icon))
                                .w(self.icon_size)
                                .h(self.icon_size)
                                .flex_shrink_0(),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(self.title_size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(self.text)
                            .child(tab.title.clone()),
                    ),
            )
            .when(!tab.domain.is_empty(), |el| {
                el.child(self.detail(tab.domain.clone(), self.muted).truncate())
            })
            .when_some(tab.container.clone(), |el, (name, color)| {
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
                                .bg(if self.high_contrast { self.text } else { color }),
                        )
                        .child(
                            self.detail(name, self.text)
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate(),
                        ),
                )
            })
    }

    fn picture(&self, picture: &Picture) -> Div {
        let layer = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center();
        match picture {
            Picture::Page(image) => layer.bg(self.picture).child(
                img(ImageSource::Render(image.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
            Picture::Placeholder => layer.bg(self.background).child(
                IconView::new(Icon::Role(IconRole::Globe))
                    .size(TAB_HOVER.placeholder_icon_size)
                    .color(self.text),
            ),
        }
    }

    fn footer(&self, tab: &PreviewSnapshot) -> Div {
        div()
            .px(TAB_HOVER.footer_padding_inline)
            .py(TAB_HOVER.footer_padding_block)
            .bg(self.footer)
            .flex()
            .flex_col()
            .gap(TAB_HOVER.status_gap)
            .when(!tab.memory.is_empty(), |el| {
                el.child(self.detail(tab.memory.clone(), self.muted))
            })
            .when(!tab.status.is_empty(), |el| {
                el.child(self.detail(tab.status.clone(), self.muted))
            })
    }

    fn detail(&self, text: SharedString, color: Rgba) -> Div {
        div()
            .text_size(self.detail_size)
            .text_color(color)
            .child(text)
    }
}

fn duration(ms: f32, cx: &App) -> Duration {
    let theme = cx.theme();
    if theme.animations_enabled(cx) {
        theme.duration(ms)
    } else {
        Duration::ZERO
    }
}

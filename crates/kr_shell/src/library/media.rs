//! Files from the user's folders as a grid, or the card that asks first.

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Entity, FontWeight, MouseButton, ObjectFit,
    Pixels, Render, Role, SharedString, Subscription, UniformListScrollHandle, WeakEntity, Window,
    bounds, canvas, div, img, point, px, size, uniform_list,
};
use kr_core::{
    core::ids::{ImageId, LibraryItemId},
    model::{
        library::{LibraryCommand, LibraryItemFlag, LibrarySection},
        menu::MenuKind,
        ui_text::library::LibraryText,
    },
    presentation::library::sections::LibraryRows,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconView, Sprite, SpriteIcon,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST, PANEL_EASE},
    },
};

use super::{
    colors::{LibraryColors, css_shadow},
    media_pulse::{MediaPulse, PulseSurfaces},
    search::{SearchEvent, SearchHeader},
};
use crate::{
    ShellSession, chrome::backdrop::core_color_to_rgba, downloads, library_calendar,
    session::library::now_unix_seconds,
};

#[derive(Clone)]
struct Tile {
    id: LibraryItemId,
    title: SharedString,
    image: Option<ImageId>,
    video: bool,
    file: bool,
}

pub(super) struct MediaSection {
    session: WeakEntity<ShellSession>,
    header: Entity<SearchHeader>,
    scroll: UniformListScrollHandle,
    rows: LibraryRows,
    tiles: Vec<Tile>,
    revision: Option<u64>,
    sprite: Entity<SpriteIcon>,
    pulse: MediaPulse,
    _subscriptions: Vec<Subscription>,
}

fn text(key: LibraryText) -> SharedString {
    kr_i18n::text(key.fluent_id())
}

impl MediaSection {
    pub(super) fn new(session: WeakEntity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let header = cx.new(|cx| SearchHeader::new(session.clone(), LibrarySection::Media, cx));
        let mut subscriptions = vec![cx.subscribe(&header, |this, _, event, cx| match event {
            SearchEvent::FiltersToggled => cx.notify(),
            SearchEvent::Dismiss => this.update_session(cx, ShellSession::dismiss_library),
        })];
        let surfaces = session
            .upgrade()
            .map_or_else(PulseSurfaces::default, |session| {
                session.read(cx).library_pulse_surfaces()
            });
        if let Some(session) = session.upgrade() {
            let signal = session.read(cx).library_signal();
            subscriptions.push(cx.observe(&signal, |_, _, cx| cx.notify()));
        }
        Self {
            session,
            header,
            scroll: UniformListScrollHandle::new(),
            rows: LibraryRows::default(),
            tiles: Vec::new(),
            revision: None,
            sprite: cx.new(|_| SpriteIcon::new(Sprite::Media, LIBRARY.opt_in_icon_size)),
            pulse: MediaPulse::new(surfaces),
            _subscriptions: subscriptions,
        }
    }

    fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, update);
        });
    }

    /// Stops the placeholders once the card is off screen.
    pub(super) fn hide(&mut self, window: &Window) {
        self.pulse.stop(window);
    }

    pub(super) const fn pulse_mut(&mut self) -> &mut MediaPulse {
        &mut self.pulse
    }

    /// Focuses the search field. Returns `false` while there is none.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = !self.rows.media_opt_in && self.revision.is_some();
        if shown {
            self.header
                .update(cx, |header, cx| header.focus(window, cx));
        }
        shown
    }

    pub(super) fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        self.header.update(cx, SearchHeader::escape)
    }

    fn sync(&mut self, session: &ShellSession, cx: &Context<Self>) {
        let library = session.store().library();
        if !library.open
            || library.section != LibrarySection::Media
            || self.revision == Some(library.revision)
        {
            return;
        }
        let Some(calendar) = library_calendar(cx) else {
            return;
        };
        self.revision = Some(library.revision);
        self.rows.rebuild(library, calendar, now_unix_seconds());
        self.tiles.clear();
        self.tiles.extend(self.rows.tiles(library).map(|item| Tile {
            id: item.id,
            title: item.title.clone().into(),
            image: item.image,
            video: item.flags.has(LibraryItemFlag::Video),
            file: item.flags.has(LibraryItemFlag::File),
        }));
    }

    fn render_tile(
        &self,
        tile: &Tile,
        index: usize,
        side: Pixels,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = tile.id;
        let hover = colors.pill_hover;
        let picture = tile.image.and_then(|image| session.resolve_image(image));
        let thumb_radius = theme.corner(|corners| corners.small, LIBRARY.thumb_radius);
        let file = tile.file;
        div()
            .id(("library-media", id.get()))
            .role(Role::ListItem)
            .aria_label(tile.title.clone())
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.tiles.len())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .p(LIBRARY.tile_padding)
            .rounded(theme.corner(|corners| corners.tile, LIBRARY.tile_radius))
            .bg(colors.pill)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_session(cx, move |session, cx| {
                    session.run_library_command(
                        LibrarySection::Media,
                        Some(id),
                        LibraryCommand::Open,
                        cx,
                    );
                });
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    let at = bounds(event.position, size(px(0.0), px(0.0)));
                    this.update_session(cx, move |session, cx| {
                        let anchor = session.library_bounds_to_frame(at);
                        let _request =
                            session.request_menu(MenuKind::LibraryItem, id.get(), anchor, full, cx);
                    });
                }),
            )
            .children(picture.map(|picture| {
                img(picture)
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Contain)
                    .rounded(thumb_radius)
                    .when(!file, |el| {
                        el.shadow(css_shadow(
                            LIBRARY_DETAIL.thumb_shadow,
                            px(0.0),
                            LIBRARY_DETAIL.thumb_shadow_offset,
                            LIBRARY_DETAIL.thumb_shadow_blur,
                            px(0.0),
                        ))
                    })
            }))
            .when(tile.video, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(LIBRARY.play_badge)
                                .p(LIBRARY.play_padding)
                                .rounded_full()
                                .bg(LIBRARY_DETAIL.play_fill)
                                .child(
                                    IconView::new(Icon::Standalone("media-play"))
                                        .size(LIBRARY.play_badge - LIBRARY.play_padding * 2.0)
                                        .color(LIBRARY_DETAIL.play_ink),
                                ),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_grid(&self, colors: LibraryColors, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let columns = LIBRARY_DETAIL.media_columns;
        let gaps = LIBRARY.grid_gap * (columns.saturating_sub(1)) as f32;
        let side = (width - (LIBRARY_LIST.list_padding + LIBRARY.grid_padding) * 2.0 - gaps)
            / columns as f32;
        uniform_list(
            "library-media-grid",
            self.tiles.len().div_ceil(columns),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(session) = this.session.upgrade() else {
                    return Vec::new();
                };
                let session = session.read(cx);
                range
                    .map(|row| {
                        let first = row * columns;
                        div()
                            .flex()
                            .gap(LIBRARY.grid_gap)
                            .px(LIBRARY.grid_padding)
                            .pb(LIBRARY.grid_gap)
                            .children(this.tiles.iter().enumerate().skip(first).take(columns).map(
                                |(index, tile)| {
                                    this.render_tile(tile, index, side, session, colors, cx)
                                },
                            ))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        .into_any_element()
    }

    /// Rounded placeholders filling the section behind the card.
    fn render_skeleton(colors: LibraryColors) -> gpui::Div {
        let fill = colors.pill;
        let shapes = canvas(
            move |area, _, _| {
                let width = f32::from(area.size.width);
                let height = f32::from(area.size.height);
                let side = f32::from(LIBRARY.skeleton_tile);
                // A whole number of tiles fills the width, as wide as needed.
                let columns = (width / side).round().max(1.0);
                let cell = width / columns;
                (cell, columns, (height / cell).ceil())
            },
            move |area, (cell, columns, rows), window, _| {
                let inset = cell * LIBRARY_DETAIL.skeleton_inset;
                let radius = px(cell * LIBRARY_DETAIL.skeleton_radius);
                let tile = size(px(cell - inset * 2.0), px(cell - inset * 2.0));
                let mut y = 0.0;
                while y < rows {
                    let mut x = 0.0;
                    while x < columns {
                        let origin = point(
                            area.origin.x + px(x * cell + inset),
                            area.origin.y + px(y * cell + inset),
                        );
                        window.paint_quad(
                            gpui::fill(bounds(origin, tile), fill).corner_radii(radius),
                        );
                        x += 1.0;
                    }
                    y += 1.0;
                }
            },
        )
        .size_full();
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .opacity(LIBRARY.skeleton_opacity)
            .child(shapes)
    }

    fn render_opt_in(
        &self,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let palette = downloads::colors(session, cx);
        let button_label = text(LibraryText::LibraryMediaOptInButton);
        let card = div()
            .id("library-media-opt-in")
            .role(Role::Group)
            .aria_label(text(LibraryText::LibraryMediaOptInTitle))
            .w_full()
            .pt(LIBRARY.opt_in_padding_top)
            .px(LIBRARY.opt_in_padding_inline)
            .pb(LIBRARY.opt_in_padding_bottom)
            .rounded(theme.corner(|corners| corners.dialog, LIBRARY.opt_in_radius))
            .bg(core_color_to_rgba(palette.opt_in))
            .border_1()
            .border_color(core_color_to_rgba(palette.opt_in_border))
            .shadow(theme.surface_shadows(css_shadow(
                with_opacity(kr_ui::color::rgb(0), LIBRARY.opt_in_shadow_alpha),
                px(0.0),
                LIBRARY.opt_in_shadow_offset,
                LIBRARY.opt_in_shadow_blur,
                px(0.0),
            )))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(
                div()
                    .size(LIBRARY.opt_in_icon_size)
                    .mb(LIBRARY.opt_in_icon_gap)
                    .child(self.sprite.clone()),
            )
            .child(
                div()
                    .mb(LIBRARY.opt_in_title_gap)
                    .text_size(theme.scale_font(LIBRARY.opt_in_title_size))
                    .font_weight(FontWeight::BOLD)
                    .child(text(LibraryText::LibraryMediaOptInTitle)),
            )
            .child(
                div()
                    .mb(LIBRARY.opt_in_body_gap)
                    .text_size(theme.scale_font(LIBRARY.opt_in_body_size))
                    .line_height(gpui::relative(LIBRARY.opt_in_body_line_height))
                    .opacity(LIBRARY.opt_in_body_opacity)
                    .child(text(LibraryText::LibraryMediaOptInBody)),
            )
            .child(
                div()
                    .id("library-media-enable")
                    .role(Role::Button)
                    .aria_label(button_label.clone())
                    .w_full()
                    .px(LIBRARY.accent_padding_inline)
                    .py(LIBRARY.accent_padding_block)
                    .rounded(theme.corner(|corners| corners.button, LIBRARY.accent_radius))
                    .bg(colors.accent)
                    .text_color(colors.accent_text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|style| style.opacity(LIBRARY_LIST.button_icon_opacity))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_session(cx, |session, cx| {
                            session.run_library_command(
                                LibrarySection::Media,
                                None,
                                LibraryCommand::Enable,
                                cx,
                            );
                        });
                    }))
                    .child(button_label),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .gap(LIBRARY.opt_in_note_gap)
                    .mt(LIBRARY.opt_in_note_margin)
                    .text_size(theme.scale_font(LIBRARY.opt_in_note_size))
                    .opacity(LIBRARY.opt_in_note_opacity)
                    .child(
                        div().flex_none().mt(px(2.0)).child(
                            IconView::new(Icon::Standalone("library-lock"))
                                .size(LIBRARY.opt_in_note_icon)
                                .color(colors.text),
                        ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_left()
                            .child(text(LibraryText::LibraryMediaOptInNote)),
                    ),
            );
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(self.pulse.wrap_placeholders(Self::render_skeleton(colors)))
            .child(
                self.pulse.wrap_card(
                    div()
                        .absolute()
                        .inset_0()
                        .px(LIBRARY.opt_in_inset)
                        .flex()
                        .items_center()
                        .child(card),
                ),
            )
            .into_any_element()
    }
}

impl Render for MediaSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let session = entity.read(cx);
        let colors = LibraryColors::resolve(session, cx);
        let width = px(session.library_layout().content_width);
        self.sync(session, cx);
        if self.rows.media_opt_in {
            self.pulse.start(window, cx);
            let card = self.render_opt_in(entity.read(cx), colors, cx);
            self.sprite.update(cx, |sprite, cx| {
                sprite.set_colors(colors.icon, colors.icon_fill, false, cx);
            });
            return card;
        }
        self.pulse.stop(window);
        let (open, toggled, travel) = {
            let header = self.header.read(cx);
            (
                header.filters_open(),
                header.toggled(),
                header.filter_travel(),
            )
        };
        let body = if let Some(empty) = self.rows.empty {
            let message = text(empty);
            div()
                .id("library-media-empty")
                .role(Role::Status)
                .aria_label(message.clone())
                .py(LIBRARY_LIST.empty_padding)
                .text_center()
                .opacity(LIBRARY.empty_opacity)
                .child(message)
                .into_any_element()
        } else {
            self.render_grid(colors, width, cx)
        };
        let results = div()
            .id("library-media-results")
            .role(Role::List)
            .aria_label(text(LibraryText::LibraryMedia))
            .relative()
            .flex_1()
            .min_h_0()
            .px(LIBRARY_LIST.list_padding)
            .pt(LIBRARY.grid_padding)
            .child(body);
        let results = if toggled && cx.theme().animations_enabled(cx) {
            results
                .with_animation(
                    ("library-media-shift", usize::from(open)),
                    Animation::new(cx.theme().duration(LIBRARY_LIST.filter_ms))
                        .with_easing(PANEL_EASE.easing()),
                    move |el, progress| {
                        el.top(travel * if open { progress } else { 1.0 - progress })
                    },
                )
                .into_any_element()
        } else {
            results
                .top(if open { travel } else { px(0.0) })
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_size(cx.theme().scale_font(LIBRARY.title_size))
            .child(self.header.clone())
            .child(results)
            .into_any_element()
    }
}

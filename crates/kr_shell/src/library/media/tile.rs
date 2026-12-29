//! One file in the grid. It redraws itself while it grows under the pointer,
//! not the grid around it.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    Context, MouseButton, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Render, RenderImage,
    Role, SharedString, SubtreeTransform, WeakEntity, Window, bounds, div, img, px, size,
    transformed,
};
use kr_core::{
    core::ids::LibraryItemId, layout::media_preview::fit_picture, model::menu::MenuKind,
};
use kr_ui::{
    ActiveTheme as _, HoverFill, Icon, IconView,
    tokens::{
        library::LIBRARY,
        library_panel::LIBRARY_DETAIL,
        media_preview::{TILE_GROW_CURVE, TILE_GROW_MS},
    },
};

use super::{file_drag::DragPress, places::tile_room};
use crate::{
    ShellSession,
    library::colors::{LibraryColors, css_shadow},
};

/// Everything that decides how a tile looks.
#[derive(Clone)]
pub(super) struct TileFace {
    pub(super) id: LibraryItemId,
    pub(super) title: SharedString,
    pub(super) path: SharedString,
    pub(super) picture: Option<Arc<RenderImage>>,
    pub(super) video: bool,
    /// The picture is the file's icon.
    pub(super) file: bool,
    /// The preview shows the picture now.
    pub(super) lifted: bool,
    pub(super) index: usize,
    pub(super) count: usize,
    pub(super) side: Pixels,
    pub(super) colors: LibraryColors,
}

/// How far the tile has grown, from 0 to 1.
#[derive(Clone, Copy, Default)]
struct Growth {
    from: f32,
    to: f32,
    started: Option<Instant>,
}

impl Growth {
    fn at(&self, now: Instant, duration: Duration) -> f32 {
        let time = self.started.map_or(1.0, |started| {
            if duration.is_zero() {
                1.0
            } else {
                (now.duration_since(started).as_secs_f32() / duration.as_secs_f32()).min(1.0)
            }
        });
        self.from + (self.to - self.from) * TILE_GROW_CURVE.evaluate(time)
    }

    fn aim(&mut self, to: f32, now: Instant, duration: Duration) {
        if self.to.to_bits() != to.to_bits() {
            *self = Self {
                from: self.at(now, duration),
                to,
                started: Some(now),
            };
        }
    }

    fn running(&self, now: Instant, duration: Duration) -> bool {
        self.started
            .is_some_and(|started| now.duration_since(started) < duration)
    }
}

pub(super) struct MediaTile {
    session: WeakEntity<ShellSession>,
    face: TileFace,
    over: bool,
    held: bool,
    growth: Growth,
    drag: DragPress,
}

impl MediaTile {
    pub(super) fn new(session: WeakEntity<ShellSession>, face: TileFace) -> Self {
        Self {
            session,
            face,
            over: false,
            held: false,
            growth: Growth::default(),
            drag: DragPress::default(),
        }
    }

    /// Takes the tile's look for the frame being drawn.
    pub(super) fn set_face(&mut self, face: TileFace) {
        self.face = face;
    }

    fn set_held(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.held != held {
            self.held = held;
            cx.notify();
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

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let started = self.drag.moved(
            event,
            &self.face.path,
            self.face.picture.as_ref(),
            &self.session,
            window,
            cx,
        );
        if started {
            self.set_held(false, cx);
            cx.stop_propagation();
        }
    }

    fn open_menu(&self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let id = self.face.id;
        let full = event.modifiers.shift;
        let at = bounds(event.position, size(px(0.0), px(0.0)));
        self.update_session(cx, move |session, cx| {
            let anchor = session.library_bounds_to_frame(at);
            let _request = session.request_menu(MenuKind::LibraryItem, id.get(), anchor, full, cx);
        });
    }

    /// How large the tile is drawn now.
    fn scale(&mut self, window: &Window, cx: &Context<Self>) -> f32 {
        let theme = cx.theme();
        if !theme.animations_enabled(cx) {
            self.growth = Growth::default();
            return 1.0;
        }
        let duration = theme.duration(TILE_GROW_MS);
        let now = Instant::now();
        let grown = self.over && !self.held;
        self.growth
            .aim(if grown { 1.0 } else { 0.0 }, now, duration);
        if self.growth.running(now, duration) {
            window.request_animation_frame();
        }
        1.0 + (LIBRARY.tile_hover_scale - 1.0) * self.growth.at(now, duration)
    }

    fn picture(&self, window: &Window, cx: &Context<Self>) -> Option<gpui::Img> {
        let face = &self.face;
        let picture = face.picture.clone().filter(|_| !face.lifted)?;
        let room = f32::from(tile_room(face.side));
        let (width, height) = fit_picture(natural_size(&picture, window), (room, room));
        Some(
            img(picture)
                .flex_none()
                .w(px(width))
                .h(px(height))
                .object_fit(ObjectFit::Fill)
                .rounded(
                    cx.theme()
                        .corner(|corners| corners.small, LIBRARY.thumb_radius),
                )
                .when(!face.file, |el| {
                    el.shadow(css_shadow(
                        LIBRARY_DETAIL.thumb_shadow,
                        px(0.0),
                        LIBRARY_DETAIL.thumb_shadow_offset,
                        LIBRARY_DETAIL.thumb_shadow_blur,
                        px(0.0),
                    ))
                }),
        )
    }
}

/// A picture's own size in DIPs.
#[expect(
    clippy::cast_precision_loss,
    reason = "a picture's side is a few thousand pixels"
)]
pub(super) fn natural_size(picture: &RenderImage, window: &Window) -> (f32, f32) {
    let pixels = picture.size(0);
    let scale = window.scale_factor();
    (
        pixels.width.0 as f32 / scale,
        pixels.height.0 as f32 / scale,
    )
}

/// The mark on a video's still picture.
pub(super) fn play_badge(side: Pixels, icon: Pixels) -> gpui::Div {
    div()
        .size(side)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(LIBRARY_DETAIL.play_fill)
        .child(
            IconView::new(Icon::Standalone("media-play"))
                .size(icon)
                .color(LIBRARY_DETAIL.play_ink),
        )
}

impl Render for MediaTile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale(window, cx);
        let picture = self.picture(window, cx);
        let face = &self.face;
        let radius = cx
            .theme()
            .corner(|corners| corners.tile, LIBRARY.tile_radius);
        let tile = div()
            .id("library-media-tile")
            .role(Role::ListItem)
            .aria_label(face.title.clone())
            .aria_position_in_set(face.index + 1)
            .aria_size_of_set(face.count)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(face.side)
            .p(LIBRARY.tile_padding)
            .rounded(radius)
            .child(HoverFill::button(face.colors.pill_hover, radius).base(face.colors.pill))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if this.over != *over {
                    this.over = *over;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    this.drag.down(event.position);
                    this.set_held(true, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.drag(event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag.up();
                    this.set_held(false, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag.up();
                    this.set_held(false, cx);
                }),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.drag.clicked() {
                    let id = this.face.id;
                    this.update_session(cx, move |session, cx| session.open_media_preview(id, cx));
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, _, cx| this.open_menu(event, cx)),
            )
            .children(picture)
            .when(face.video && !face.lifted, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(play_badge(
                            LIBRARY.play_badge,
                            LIBRARY.play_badge - LIBRARY.play_padding * 2.0,
                        )),
                )
            });
        if scale <= 1.0 {
            tile.into_any_element()
        } else {
            // The tile keeps its own area for the pointer, so its edge doesn't
            // flicker while it grows.
            transformed(
                tile,
                SubtreeTransform {
                    scale,
                    ..SubtreeTransform::default()
                },
            )
            .paint_only()
            .into_any_element()
        }
    }
}

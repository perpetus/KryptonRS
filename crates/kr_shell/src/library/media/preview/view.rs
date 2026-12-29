//! The preview itself: a shade over the window, the card, and the picture on
//! its way out of the grid. The browser plays videos in a window above it.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, FocusHandle, KeyDownEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, Render, Rgba, Role, SubtreeTransform, Task, WeakEntity,
    Window, bounds, div, img, px, size, transformed,
};
use kr_core::{
    core::geometry::Rect,
    layout::media_preview::{MediaPreviewLayout, media_preview_layout},
    model::{library::LibrarySection, library_media::MediaPlayerPlace, menu::MenuKind},
    state::media_preview::MediaPreview,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, Theme,
    color::with_opacity,
    tokens::media_preview::{
        MORPH_MS, PICTURE_RADIUS, PICTURE_WAIT, PLAY_BADGE, PLAY_ICON, SHADE_DARK, SHADE_LIGHT,
        SHADOW, SHADOW_BLUR, SHADOW_OFFSET, STAGE_DARK, STAGE_LIGHT,
    },
};

use super::{
    file::ShownFile,
    morph::{Moment, Morph, transform},
    open_file,
};
use crate::{
    ShellSession,
    chrome::content_dialog::DialogLook,
    library::{
        colors::css_shadow,
        media::{
            MediaSection,
            file_drag::DragPress,
            places::{GridPlaces, tile_room},
            tile::play_badge,
        },
    },
};

pub(super) struct PreviewView {
    session: WeakEntity<ShellSession>,
    places: Rc<GridPlaces>,
    grid: WeakEntity<MediaSection>,
    focus: FocusHandle,
    /// The file that the user chose last.
    target: Option<MediaPreview>,
    /// The Library's state when the file on screen was read.
    revision: u64,
    client: Rect,
    /// The chosen file is shown even without its large picture.
    waited: bool,
    wait: Option<Task<()>>,
    shown: Option<ShownFile>,
    morph: Morph,
    exit: Duration,
    /// Puts everything back once the closing motion is over.
    end: Option<Task<()>>,
    player: Option<MediaPlayerPlace>,
    press: DragPress,
    more: Rc<Cell<Bounds<Pixels>>>,
    focus_requested: bool,
}

impl PreviewView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        places: Rc<GridPlaces>,
        grid: WeakEntity<MediaSection>,
        cx: &Context<Self>,
    ) -> Self {
        Self {
            session,
            places,
            grid,
            focus: cx.focus_handle(),
            target: None,
            revision: 0,
            client: Rect::default(),
            waited: false,
            wait: None,
            shown: None,
            morph: Morph::default(),
            exit: Duration::ZERO,
            end: None,
            player: None,
            press: DragPress::default(),
            more: Rc::default(),
            focus_requested: false,
        }
    }

    pub(super) const fn session(&self) -> &WeakEntity<ShellSession> {
        &self.session
    }

    pub(super) const fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// How long the closing motion takes that `close` started.
    pub(super) const fn exit(&self) -> Duration {
        self.exit
    }

    pub(super) fn more_bounds(&self) -> Rc<Cell<Bounds<Pixels>>> {
        Rc::clone(&self.more)
    }

    /// Forgets the last file, also one that is still on its way back.
    pub(super) fn start(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.end = None;
        self.shown = None;
        self.morph = Morph::default();
        self.focus_requested = false;
        self.lift(None, cx);
        cx.notify();
    }

    /// Follows the store's open file and the window's size.
    pub(super) fn show(&mut self, preview: MediaPreview, client: Rect, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let revision = session.read(cx).store().library().revision;
        if self.target == Some(preview) && self.revision == revision && self.client == client {
            return;
        }
        if self.target.is_none_or(|target| target.item != preview.item) {
            self.waited = false;
            self.wait = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(PICTURE_WAIT).await;
                let _closed = view.update(cx, |view, cx| {
                    view.waited = true;
                    view.advance(cx);
                });
            }));
        }
        self.target = Some(preview);
        self.revision = revision;
        self.client = client;
        self.advance(cx);
        cx.notify();
    }

    /// Puts the chosen file on screen once there is something to see. Until
    /// then the one before it stays.
    fn advance(&mut self, cx: &mut Context<Self>) {
        let Some((target, session)) = self.target.zip(self.session.upgrade()) else {
            return;
        };
        let session = session.read(cx);
        let Some(item) = session.store().library().find_item(target.item) else {
            return;
        };
        let file = ShownFile::new(item, target.image, session, cx);
        let previous = self.shown.as_ref().map(|shown| shown.id);
        if previous != Some(target.item) {
            if !(target.answered || file.plays || self.waited) {
                self.place_player(None, cx);
                return;
            }
            self.lift(Some(target.item), cx);
            if previous.is_some() {
                // The preview closes into this file's tile.
                self.places.reveal(target.item);
            }
        }
        self.shown = Some(file);
        if self.morph.waiting() {
            let duration = Self::morph_time(cx.theme(), cx);
            self.morph.start_opening(Instant::now(), duration);
        }
        cx.notify();
    }

    fn morph_time(theme: &Theme, cx: &App) -> Duration {
        if theme.animations_enabled(cx) {
            theme.duration(MORPH_MS)
        } else {
            Duration::ZERO
        }
    }

    /// Sends the picture back to its tile. `exit` tells how long that takes.
    pub(super) fn close(&mut self, animate: bool, cx: &mut Context<Self>) {
        self.target = None;
        self.wait = None;
        self.place_player(None, cx);
        self.exit = if animate && self.shown.is_some() {
            Self::morph_time(cx.theme(), cx)
        } else {
            Duration::ZERO
        };
        if self.exit.is_zero() {
            self.finish(cx);
            return;
        }
        let duration = self.exit;
        self.morph.start_closing(Instant::now(), duration);
        self.end = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(duration).await;
            let _closed = view.update(cx, Self::finish);
        }));
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        self.morph = Morph::default();
        self.lift(None, cx);
        self.update_session(cx, |session, cx| {
            session.set_media_preview_file(None, (0, 0), cx);
        });
        cx.notify();
    }

    /// Takes a file's picture out of the grid while the preview shows it.
    fn lift(&self, file: Option<kr_core::core::ids::LibraryItemId>, cx: &mut Context<Self>) {
        if self.places.lift(file) {
            let grid = self.grid.clone();
            cx.defer(move |cx| {
                let _closed = grid.update(cx, |_, cx| cx.notify());
            });
        }
    }

    /// Takes the keyboard back for the preview.
    pub(super) fn request_focus(&mut self, cx: &mut Context<Self>) {
        self.focus_requested = true;
        cx.notify();
    }

    pub(super) fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, update);
        });
    }

    fn place_player(&mut self, place: Option<MediaPlayerPlace>, cx: &mut Context<Self>) {
        if self.player != place {
            self.player = place;
            self.update_session(cx, move |session, cx| session.set_media_player(place, cx));
        }
    }

    pub(super) fn open_outside(&self, cx: &mut Context<Self>) {
        if let Some(file) = self.shown.as_ref().map(|shown| shown.id) {
            self.update_session(cx, move |session, cx| open_file(session, file, cx));
        }
    }

    /// Asks the browser for the file's menu beside `area`.
    pub(super) fn open_menu(&self, area: Bounds<Pixels>, full: bool, cx: &mut Context<Self>) {
        let Some(file) = self.shown.as_ref().map(|shown| shown.id) else {
            return;
        };
        let anchor = Rect {
            x: self.client.x + f32::from(area.origin.x),
            y: self.client.y + f32::from(area.origin.y),
            width: area.size.width.into(),
            height: area.size.height.into(),
        };
        self.update_session(cx, move |session, cx| {
            let _request =
                session.request_menu(MenuKind::LibraryItem, file.get(), anchor, full, cx);
        });
    }

    fn on_right_click(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let at = bounds(event.position, size(px(0.0), px(0.0)));
        self.open_menu(at, event.modifiers.shift, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let forward = match event.keystroke.key.as_str() {
            "left" => false,
            "right" => true,
            _ => return,
        };
        cx.stop_propagation();
        self.step(forward, cx);
    }

    fn on_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let started = self.press.moved(
            event,
            &shown.path,
            shown.picture(),
            &self.session,
            window,
            cx,
        );
        if started {
            cx.stop_propagation();
        }
    }

    /// The picture's place in the grid, in this window. None while its tile is
    /// scrolled away or the grid is closed.
    fn tile(&self, shown: &ShownFile, window: &Window, cx: &App) -> Option<Rect> {
        let session = self.session.upgrade()?;
        let session = session.read(cx);
        let library = session.store().library();
        if !library.open || library.section != LibrarySection::Media {
            return None;
        }
        let picture = self.places.picture(shown.id, shown.grid_size(window))?;
        let mut tile = session.library_bounds_to_frame(picture);
        tile.x -= self.client.x;
        tile.y -= self.client.y;
        Some(tile)
    }

    /// What lies behind the card. A click there closes the preview.
    fn backdrop(shade: Div, cx: &Context<Self>) -> gpui::Stateful<Div> {
        shade
            .id("media-preview-shade")
            .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))
    }

    fn render_card(
        &self,
        shown: &ShownFile,
        layout: MediaPreviewLayout,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let look = DialogLook::new(theme);
        let stage = if theme.system.high_contrast {
            look.base()
        } else if theme.appearance == Appearance::Dark {
            STAGE_DARK
        } else {
            STAGE_LIGHT
        };
        let chosen = self.target.map_or(shown.id, |target| target.item);
        at(layout.card)
            .occlude()
            .flex()
            .flex_col()
            .rounded(theme.corner(|corners| corners.dialog, theme.radii.overlay_resource))
            .border(look.stroke_width())
            .border_color(look.stroke())
            .bg(look.base())
            .shadow(theme.surface_shadows(css_shadow(
                SHADOW,
                px(0.0),
                SHADOW_OFFSET,
                SHADOW_BLUR,
                px(0.0),
            )))
            .overflow_hidden()
            .child(self.render_header(shown, chosen, theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(look.rule())
                    .bg(stage)
                    .on_mouse_up(MouseButton::Right, cx.listener(Self::on_right_click)),
            )
    }

    /// The picture at `place`, drawn at `scale`, which its corners make up for.
    fn render_picture(
        shown: &ShownFile,
        place: Rect,
        scale: f32,
        opens_outside: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let radius = theme.corner(|corners| corners.small, PICTURE_RADIUS) / scale.max(0.01);
        at(place)
            .id("media-preview-picture")
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                    this.press.down(event.position);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.on_drag(event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.press.up()),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.press.up()),
            )
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_right_click))
            .children(shown.picture().map(|picture| {
                img(std::sync::Arc::clone(picture))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(radius)
            }))
            .when(opens_outside, |el| {
                el.child(
                    play_badge(PLAY_BADGE, PLAY_ICON)
                        .id("media-preview-play")
                        .role(Role::Button)
                        .aria_label(t!("library-media-open"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.press.clicked() {
                                this.open_outside(cx);
                            }
                        })),
                )
            })
            .into_any_element()
    }
}

/// An element at `rect` in this window.
fn at(rect: Rect) -> Div {
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
}

fn shade(theme: &Theme, opacity: f32) -> Div {
    let color: Rgba = if theme.system.high_contrast {
        return DialogLook::new(theme).smoke(opacity);
    } else if theme.appearance == Appearance::Dark {
        SHADE_DARK
    } else {
        SHADE_LIGHT
    };
    div()
        .absolute()
        .inset_0()
        .bg(with_opacity(color, color.a * opacity))
}

/// A layer as large as the window, somewhere on the preview's way.
fn layer(content: impl IntoElement, transform: SubtreeTransform, moment: Moment) -> AnyElement {
    let layer = div().absolute().inset_0().child(content);
    if moment.way >= 1.0 && transform.opacity >= 1.0 {
        layer.into_any_element()
    } else {
        transformed(layer, transform).into_any_element()
    }
}

impl Render for PreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_requested) {
            window.activate_window();
            self.focus.focus(window, cx);
        }
        let root = div()
            .id("media-preview")
            .role(Role::Dialog)
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .on_key_down(cx.listener(Self::on_key_down));
        let Some(shown) = self.shown.clone() else {
            // The window already takes the pointer, but shows nothing yet.
            return root.child(Self::backdrop(div().absolute().inset_0(), cx));
        };
        let theme = cx.theme().clone();
        let (moment, moving) = self.morph.sample(Instant::now());
        if moving {
            window.request_animation_frame();
        }
        let area = window.viewport_size();
        let layout = media_preview_layout(area.width.into(), area.height.into());
        let room = f32::from(tile_room(self.places.side()));
        let place = shown.picture_in(layout.picture, room, window);
        let tile = if moment.way < 1.0 {
            self.tile(&shown, window, cx)
        } else {
            None
        };
        let way = transform(moment.way, tile, place, area);
        let picture_opacity = if tile.is_some() { 1.0 } else { moment.plain };

        let owner = self
            .session
            .upgrade()
            .and_then(|session| session.read(cx).host().browser_layer_owner(window));
        let chosen = self.target.is_some_and(|target| target.item == shown.id);
        let player = owner
            .filter(|_| shown.plays && chosen && self.morph.open())
            .map(|owner| {
                let mut bounds = shown.player_in(layout.picture, window);
                bounds.x += self.client.x;
                bounds.y += self.client.y;
                MediaPlayerPlace {
                    bounds,
                    radius: theme.corner(|corners| corners.small, PICTURE_RADIUS).into(),
                    owner,
                }
            });
        self.place_player(player, cx);

        let opens_outside = shown.video && !(shown.plays && owner.is_some());
        let card = self.render_card(&shown, layout, &theme, cx);
        let picture = Self::render_picture(&shown, place, way.scale, opens_outside, &theme, cx);
        root.aria_label(shown.title)
            .child(Self::backdrop(shade(&theme, moment.shade), cx))
            .child(layer(
                card,
                SubtreeTransform {
                    opacity: moment.card,
                    ..way
                },
                moment,
            ))
            .child(layer(
                picture,
                SubtreeTransform {
                    opacity: picture_opacity,
                    ..way
                },
                moment,
            ))
    }
}

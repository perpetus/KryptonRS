use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    App, FontWeight, IntoElement, ObjectFit, RenderImage, RenderOnce, Role, SharedString,
    WeakEntity, Window, div, img,
};
use kr_core::{
    core::{flags::Flags, ids::MediaId},
    model::{
        media::{MediaCommand, MediaFlag},
        ui_text::media::MediaText,
    },
    presentation::library::{media::MediaCard, palette::LibraryPalette},
};
use kr_ui::{
    ActiveTheme as _, HoverFill, IconRole, IconView, Theme,
    tokens::{library::MEDIA_CONTROLS, motion::MEDIA_ARTWORK_FADE_MS},
};

use crate::{ShellSession, chrome::backdrop::core_color_to_rgba};

use super::slider::{MediaSlider, Scrub, time_text};

#[derive(Default)]
struct ArtworkState {
    captured: bool,
    current: Option<Arc<RenderImage>>,
    previous: Option<Arc<RenderImage>>,
    started: Option<Instant>,
}

struct ArtworkFade {
    previous: Option<Arc<RenderImage>>,
    fraction: f32,
}

impl ArtworkState {
    fn sample(
        &mut self,
        next: Option<&Arc<RenderImage>>,
        theme: &Theme,
        animate: bool,
    ) -> Option<ArtworkFade> {
        let changed = match (&self.current, next) {
            (Some(current), Some(next)) => !Arc::ptr_eq(current, next),
            (None, None) => false,
            (None, Some(_)) | (Some(_), None) => true,
        };
        if changed {
            self.previous = self.current.take();
            self.current = next.cloned();
            self.started = (self.captured && animate).then(Instant::now);
        }
        self.captured = true;
        let duration = theme.duration(MEDIA_ARTWORK_FADE_MS);
        if !animate
            || self
                .started
                .is_some_and(|start| start.elapsed() >= duration)
        {
            self.started = None;
            self.previous = None;
        }
        let start = self.started?;
        Some(ArtworkFade {
            previous: self.previous.clone(),
            fraction: (start.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0),
        })
    }
}

#[derive(Clone, IntoElement)]
pub(super) struct MediaCardView {
    id: MediaId,
    title: SharedString,
    artist: SharedString,
    flags: Flags<MediaFlag>,
    icon: Option<Arc<RenderImage>>,
    position: f64,
    duration: f64,
    position_visible: bool,
    expanded: bool,
    reveal: f32,
    notes_visible: bool,
    interactive: bool,
    palette: LibraryPalette,
    session: WeakEntity<ShellSession>,
}

impl MediaCardView {
    pub(super) fn new(
        card: MediaCard<'_>,
        model: &ShellSession,
        session: WeakEntity<ShellSession>,
        position: f64,
        expanded: bool,
        palette: LibraryPalette,
    ) -> Self {
        let value = card.value;
        Self {
            id: value.id,
            title: value.title.clone().into(),
            artist: value.artist.clone().into(),
            flags: value.flags,
            icon: card.icon.and_then(|id| model.resolve_image(id)),
            position,
            duration: value.duration,
            position_visible: card.position_visible,
            expanded,
            reveal: 1.0,
            notes_visible: false,
            interactive: true,
            palette,
            session,
        }
    }

    fn button(
        &self,
        command: MediaCommand,
        icon: IconRole,
        label: MediaText,
        enabled: bool,
        theme: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        let session = self.session.clone();
        let id = self.id;
        let t = MEDIA_CONTROLS;
        let ink = if matches!(icon, IconRole::MicrophoneOff | IconRole::CameraOff) {
            t.muted_red
        } else {
            theme.chrome_ink.icon
        };
        let radius = theme.corner(|corners| corners.toolbar_button, t.button_radius);
        div()
            .id(("media-command", command as u64))
            .when(self.interactive, |el| {
                el.role(Role::Button)
                    .aria_label(kr_i18n::text(label.fluent_id()))
                    .aria_disabled(!enabled)
            })
            .size(t.button_size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .rounded(radius)
            .when(self.interactive && enabled, |el| {
                el.child(
                    HoverFill::button(theme.palette.button_hover, radius)
                        .pressed(theme.palette.button_pressed),
                )
            })
            .child(
                IconView::new(icon)
                    .enabled(enabled)
                    .color(ink)
                    .size(theme.spacing.icon_size),
            )
            .when(self.interactive && enabled, |el| {
                el.on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    send_command(&session, id, command, cx);
                })
            })
    }

    fn controls(&self, theme: &Theme, artwork: Option<ArtworkFade>) -> impl IntoElement + use<> {
        use MediaCommand as Command;
        use MediaFlag as Flag;
        use MediaText as Label;
        let t = MEDIA_CONTROLS;
        let make = |command, role, label, required| {
            self.button(command, role, label, self.flags.has(required), theme)
        };
        let is_sharing = self.flags.has(Flag::Sharing);
        let playing = self.flags.has(Flag::Playing);
        let muted = self.flags.has(Flag::Muted);
        let mic_off = self.flags.has(Flag::MicrophoneMuted);
        let camera_off = self.flags.has(Flag::CameraMuted);
        let icon_size = theme.spacing.icon_size;
        let has_image =
            self.icon.is_some() || artwork.as_ref().is_some_and(|fade| fade.previous.is_some());
        let id = self.id;
        let session = self.session.clone();
        let fallback = || {
            IconView::new(IconRole::Screen)
                .size(icon_size)
                .color(theme.chrome_ink.icon)
        };
        let icon = |image: Option<&Arc<RenderImage>>| {
            image.map_or_else(
                || fallback().into_any_element(),
                |image| {
                    img(image.clone())
                        .size(icon_size)
                        .object_fit(ObjectFit::Contain)
                        .into_any_element()
                },
            )
        };
        let opacity = artwork.as_ref().map_or(1.0, |fade| fade.fraction);
        let face = div()
            .relative()
            .size(icon_size)
            .when(self.interactive && has_image, |el| {
                el.group_hover("media-focus", |el| el.opacity(0.0))
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(opacity)
                    .child(icon(self.icon.as_ref())),
            )
            .when_some(artwork, |el, fade| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(1.0 - fade.fraction)
                        .child(icon(fade.previous.as_ref())),
                )
            });
        let radius = theme.corner(|corners| corners.toolbar_button, t.button_radius);
        let focus = div()
            .id("media-focus-icon")
            .when(self.interactive, |el| {
                el.role(Role::Button)
                    .aria_label(kr_i18n::text(Label::MediaFocus.fluent_id()))
                    .group("media-focus")
                    .child(HoverFill::button(theme.palette.button_hover, radius))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        send_command(&session, id, Command::Focus, cx);
                    })
            })
            .relative()
            .size(t.button_size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(face)
            .when(self.interactive && has_image, |el| {
                el.child(
                    div()
                        .absolute()
                        .opacity(0.0)
                        .group_hover("media-focus", |el| el.opacity(1.0))
                        .child(fallback()),
                )
            });
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(t.controls_gap)
            .child(focus)
            .when(!is_sharing, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_1()
                        .max_w(t.playback_max_width)
                        .child(make(
                            Command::Previous,
                            IconRole::Previous,
                            Label::MediaPrevious,
                            Flag::CanPrevious,
                        ))
                        .child(make(
                            Command::PlayPause,
                            if playing {
                                IconRole::Pause
                            } else {
                                IconRole::Play
                            },
                            if playing {
                                Label::MediaPause
                            } else {
                                Label::MediaPlay
                            },
                            Flag::CanPlayPause,
                        ))
                        .child(make(
                            Command::Next,
                            IconRole::Next,
                            Label::MediaNext,
                            Flag::CanNext,
                        )),
                )
                .child(self.button(
                    Command::ToggleMute,
                    if muted {
                        IconRole::SpeakerOff
                    } else {
                        IconRole::Speaker
                    },
                    if muted {
                        Label::MediaUnmute
                    } else {
                        Label::MediaMute
                    },
                    true,
                    theme,
                ))
            })
            .when(is_sharing, |el| {
                el.child(div().flex_1()).child(
                    div()
                        .flex()
                        .gap(t.button_spacing)
                        .child(make(
                            Command::ToggleMicrophone,
                            if mic_off {
                                IconRole::MicrophoneOff
                            } else {
                                IconRole::Microphone
                            },
                            Label::MediaMicrophone,
                            Flag::CanToggleMicrophone,
                        ))
                        .child(make(
                            Command::ToggleCamera,
                            if camera_off {
                                IconRole::CameraOff
                            } else {
                                IconRole::Camera
                            },
                            Label::MediaCamera,
                            Flag::CanToggleCamera,
                        )),
                )
            })
    }
}

impl RenderOnce for MediaCardView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ("media-card", self.id.get());
        let scrub = window
            .use_keyed_state(key, cx, |_, _| Scrub::default())
            .read(cx)
            .clone();
        let notes = if self.notes_visible {
            let ink = cx.theme().palette.text;
            super::notes::playback_notes(
                self.id,
                self.flags.has(MediaFlag::Playing) && !self.flags.has(MediaFlag::Muted),
                ink,
                window,
                cx,
            )
        } else {
            None
        };
        let artwork = if self.interactive {
            let state = window.use_keyed_state(("media-artwork", self.id.get()), cx, |_, _| {
                RefCell::new(ArtworkState::default())
            });
            let theme = cx.theme();
            state.read(cx).borrow_mut().sample(
                self.icon.as_ref(),
                theme,
                theme.animations_enabled(cx),
            )
        } else {
            None
        };
        if artwork.is_some() {
            window.request_animation_frame();
        }
        let theme = cx.theme();
        let t = MEDIA_CONTROLS;
        let row_motion = |row: gpui::Div| {
            row.relative()
                .top(t.reveal_offset * (1.0 - self.reveal))
                .opacity(self.reveal)
        };
        let controls = self.controls(theme, artwork);
        let info = self.expanded.then(|| {
            row_motion(div())
                .w_full()
                .flex()
                .items_start()
                .pt(t.info_padding)
                .pb(t.info_padding)
                .pl(t.info_padding)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(theme.scale_font(theme.typography.size_workspace))
                                .font_weight(FontWeight::MEDIUM)
                                .child(self.title.clone()),
                        )
                        .when(!self.artist.is_empty(), |el| {
                            el.child(
                                div()
                                    .truncate()
                                    .opacity(t.artist_opacity)
                                    .text_size(theme.scale_font(theme.typography.size_small))
                                    .child(self.artist.clone()),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(t.button_spacing)
                        .when(
                            self.flags.has(MediaFlag::CanPictureInPicture)
                                && !self.flags.has(MediaFlag::Sharing),
                            |el| {
                                el.child(self.button(
                                    MediaCommand::TogglePictureInPicture,
                                    IconRole::PictureInPicture,
                                    MediaText::MediaPictureInPicture,
                                    true,
                                    theme,
                                ))
                            },
                        )
                        .child(self.button(
                            MediaCommand::Close,
                            IconRole::Close,
                            MediaText::MediaClose,
                            true,
                            theme,
                        )),
                )
        });
        let id = self.id;
        let session = self.session.clone();
        let rtl = session
            .upgrade()
            .is_some_and(|session| session.read(cx).store().window().right_to_left);
        let time = |seconds| {
            div()
                .flex_none()
                .text_size(t.time_size)
                .font_weight(FontWeight::MEDIUM)
                .opacity(t.time_opacity)
                .child(time_text(seconds))
        };
        let progress = (self.expanded && self.position_visible).then(|| {
            row_motion(div())
                .w_full()
                .h(t.progress_row_height)
                .flex()
                .items_center()
                .child(time(scrub.read(self.position)))
                .child(MediaSlider {
                    id,
                    session: self.session,
                    scrub,
                    position: self.position,
                    duration: self.duration,
                    enabled: self.flags.has(MediaFlag::CanSeek),
                    interactive: self.interactive,
                    rtl,
                    fill: core_color_to_rgba(self.palette.progress),
                })
                .child(time(self.duration))
        });
        div()
            .id(key)
            .when(self.interactive, |el| {
                el.role(Role::Group).aria_label(self.title)
            })
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .px(t.card_padding_inline)
            .py(t.card_padding_block)
            .bg(core_color_to_rgba(self.palette.card))
            .border_1()
            .border_color(core_color_to_rgba(self.palette.card_outline))
            .rounded(theme.corner(|corners| corners.card, t.card_radius))
            .when(self.interactive, |el| {
                el.on_click(move |_, _, cx| send_command(&session, id, MediaCommand::Focus, cx))
            })
            .children(info)
            .children(progress)
            .child(controls)
            .children(notes)
    }
}

impl MediaCardView {
    pub(super) const fn id(&self) -> MediaId {
        self.id
    }

    pub(super) fn decorative(&self) -> Self {
        Self {
            interactive: false,
            notes_visible: false,
            ..self.clone()
        }
    }

    pub(super) const fn motion(mut self, fraction: f32, notes_visible: bool) -> Self {
        self.reveal = fraction;
        self.notes_visible = notes_visible;
        self
    }
}

fn send_command(
    session: &WeakEntity<ShellSession>,
    id: MediaId,
    command: MediaCommand,
    cx: &mut App,
) {
    let session = session.clone();
    cx.defer(move |cx| {
        let Some(session) = session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        if model.store().can_send_media_command(id, command) {
            let browser = Rc::clone(model.browser());
            browser.media_command(id, command, cx);
        }
    });
}

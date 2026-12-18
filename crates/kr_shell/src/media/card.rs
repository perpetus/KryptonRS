use std::{rc::Rc, sync::Arc};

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
use kr_ui::{ActiveTheme as _, IconRole, IconView, Theme, tokens::library::MEDIA_CONTROLS};

use crate::{ShellSession, chrome::backdrop::core_color_to_rgba};

use super::slider::{MediaSlider, Scrub, time_text};

#[derive(IntoElement)]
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
        div()
            .id(("media-command", command as u64))
            .role(Role::Button)
            .aria_label(kr_i18n::text(label.fluent_id()))
            .aria_disabled(!enabled)
            .size(t.button_size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.resolve_radius(t.button_radius))
            .when(enabled, |el| {
                el.hover(|s| s.bg(theme.palette.button_hover))
                    .active(|s| s.bg(theme.palette.button_pressed))
            })
            .child(
                IconView::new(icon)
                    .enabled(enabled)
                    .color(ink)
                    .size(theme.spacing.icon_size),
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if enabled {
                    send_command(&session, id, command, cx);
                }
            })
    }

    fn controls(&self, theme: &Theme) -> impl IntoElement + use<> {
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
        let focus = self.button(
            Command::Focus,
            IconRole::Screen,
            Label::MediaFocus,
            true,
            theme,
        );
        let icon_size = theme.spacing.icon_size;
        let focus = self.icon.as_ref().map_or_else(
            || focus.into_any_element(),
            |image| {
                let session = self.session.clone();
                let id = self.id;
                div()
                    .id("media-focus-icon")
                    .role(Role::Button)
                    .aria_label(kr_i18n::text(Label::MediaFocus.fluent_id()))
                    .group("media-focus")
                    .relative()
                    .size(t.button_size)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme.resolve_radius(t.button_radius))
                    .hover(|el| el.bg(theme.palette.button_hover))
                    .child(
                        div()
                            .group_hover("media-focus", |el| el.opacity(0.0))
                            .child(
                                img(image.clone())
                                    .size(icon_size)
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .opacity(0.0)
                            .group_hover("media-focus", |el| el.opacity(1.0))
                            .child(IconView::new(IconRole::Screen).size(icon_size)),
                    )
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        send_command(&session, id, Command::Focus, cx);
                    })
                    .into_any_element()
            },
        );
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
        let theme = cx.theme();
        let t = MEDIA_CONTROLS;
        let controls = self.controls(theme);
        let info = self.expanded.then(|| {
            div()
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
        let time = |seconds| {
            div()
                .flex_none()
                .text_size(t.time_size)
                .font_weight(FontWeight::MEDIUM)
                .opacity(t.time_opacity)
                .child(time_text(seconds))
        };
        let progress = (self.expanded && self.position_visible).then(|| {
            div()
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
                    fill: core_color_to_rgba(self.palette.progress),
                })
                .child(time(self.duration))
        });
        div()
            .id(key)
            .role(Role::Group)
            .aria_label(self.title)
            .w_full()
            .flex()
            .flex_col()
            .px(t.card_padding_inline)
            .py(t.card_padding_block)
            .bg(core_color_to_rgba(self.palette.card))
            .border_1()
            .border_color(core_color_to_rgba(self.palette.card_outline))
            .rounded(theme.resolve_radius(t.card_radius))
            .on_click(move |_, _, cx| send_command(&session, id, MediaCommand::Focus, cx))
            .children(info)
            .children(progress)
            .child(controls)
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

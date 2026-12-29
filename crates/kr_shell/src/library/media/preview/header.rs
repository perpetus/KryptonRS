//! The row above the picture: its name, the files beside it and what to do
//! with it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, SharedString, canvas, div, px};
use kr_core::{
    core::ids::LibraryItemId, metrics::media_preview::HEADER_HEIGHT,
    presentation::library::media_files::media_neighbors,
};
use kr_i18n::t;
use kr_ui::{
    FocusStop, IconButton, IconRole, Theme,
    color::with_opacity,
    tokens::media_preview::{
        BUTTON_ICON, BUTTON_SIZE, DATE_MARGIN, DATE_OPACITY, HEADER_GAP, HEADER_PADDING,
        NAME_MARGIN, OPEN_FILL, OPEN_HEIGHT, OPEN_HOVER, OPEN_PADDING_INLINE, TEXT_SIZE,
    },
};

use super::{file::ShownFile, view::PreviewView};
use crate::ShellSession;

fn button(id: &'static str, icon: IconRole, label: SharedString, theme: &Theme) -> IconButton {
    IconButton::new(id, icon, label)
        .size(BUTTON_SIZE)
        .icon_size(BUTTON_ICON)
        .color(theme.palette.text)
        .tab_stop()
}

impl PreviewView {
    /// `chosen` is the file that the arrows start from, which can be ahead of
    /// the one on screen.
    pub(super) fn render_header(
        &self,
        shown: &ShownFile,
        chosen: LibraryItemId,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let (previous, next) = self.session().upgrade().map_or((None, None), |session| {
            media_neighbors(session.read(cx).store().library(), chosen)
        });
        let more = self.more_bounds();
        let radius = theme.corner(|corners| corners.button, theme.radii.button);
        let label = if shown.opener.is_empty() {
            t!("library-media-open")
        } else {
            t!("library-media-open-in", app = &shown.opener)
        };
        let ink = theme.palette.text;
        let open = div()
            .id("media-preview-open")
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .h(OPEN_HEIGHT)
            .px(OPEN_PADDING_INLINE)
            .flex()
            .items_center()
            .rounded(radius)
            .bg(with_opacity(ink, OPEN_FILL))
            .hover(move |style| style.bg(with_opacity(ink, OPEN_HOVER)))
            .on_click(cx.listener(|this, _, _, cx| this.open_outside(cx)))
            .child(label);
        div()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .px(HEADER_PADDING)
            .flex()
            .items_center()
            .gap(HEADER_GAP)
            .text_size(theme.scale_font(TEXT_SIZE))
            .child(
                button(
                    "media-preview-close",
                    IconRole::Close,
                    t!("library-media-close"),
                    theme,
                )
                .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx))),
            )
            .child(
                button(
                    "media-preview-previous",
                    IconRole::Back,
                    t!("library-media-previous"),
                    theme,
                )
                .enabled(previous.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                button(
                    "media-preview-next",
                    IconRole::Forward,
                    t!("library-media-next"),
                    theme,
                )
                .enabled(next.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                div()
                    .min_w_0()
                    .ml(NAME_MARGIN)
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(shown.title.clone()),
            )
            .children(shown.age.clone().map(|age| {
                div()
                    .flex_none()
                    .ml(DATE_MARGIN)
                    .opacity(DATE_OPACITY)
                    .child(age)
            }))
            .child(div().flex_1())
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        canvas(
                            {
                                let more = Rc::clone(&more);
                                move |area, window, _| more.set(window.visual_bounds(area))
                            },
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        button(
                            "media-preview-more",
                            IconRole::More,
                            t!("library-more-options"),
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_menu(more.get(), false, cx);
                        })),
                    ),
            )
            .child(FocusStop::new(open, radius))
    }

    pub(super) fn step(&self, forward: bool, cx: &mut Context<Self>) {
        self.update_session(cx, move |session, cx| {
            session.step_media_preview(forward, cx);
        });
    }

    pub(super) fn dismiss(&self, cx: &mut Context<Self>) {
        self.update_session(cx, ShellSession::close_media_preview);
    }
}

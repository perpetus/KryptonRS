//! Passive toast notification view (`shell_view.cpp:1135-1206`).

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{Context, MouseButton, Pixels, Render, SharedString, Window, div, px};
use kr_core::presentation::theme_gradient::ThemeGradient;
use kr_ui::{
    ActiveTheme as _, HoverFill, IconRole, IconView,
    tokens::{chrome::NOTIFICATION, motion::COPY_FEEDBACK_MS},
};

use crate::chrome::backdrop::core_color_to_rgba;

/// Lightweight non-interactive notification toast rendered inside a passive
/// `WindowKind::AnchoredPopup`.
pub(super) struct NotificationView {
    text: SharedString,
    gradient: ThemeGradient,
    share: Option<super::ShareAction>,
    copied: bool,
    fade_start: Option<Instant>,
    fade_running: bool,
}

impl NotificationView {
    pub(super) fn new(
        text: String,
        gradient: ThemeGradient,
        share: Option<super::ShareAction>,
        copied: bool,
        allow_close: Rc<Cell<bool>>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Self {
        let reduce_motion = !cx.theme().animations_enabled(cx);
        window.on_window_should_close(cx, move |_, _| allow_close.get());
        Self {
            text: SharedString::from(text),
            gradient,
            share,
            copied,
            fade_start: (!reduce_motion).then(Instant::now),
            fade_running: !reduce_motion,
        }
    }

    pub(super) fn set_content(
        &mut self,
        text: String,
        gradient: ThemeGradient,
        share: Option<super::ShareAction>,
        copied: bool,
        cx: &mut Context<Self>,
    ) {
        self.text = SharedString::from(text);
        self.gradient = gradient;
        self.share = share;
        self.copied = copied;
        let reduce_motion = !cx.theme().animations_enabled(cx);
        self.fade_start = (!reduce_motion).then(Instant::now);
        self.fade_running = !reduce_motion;
        cx.notify();
    }

    pub(super) fn stop_animation(&mut self, _cx: &mut Context<Self>) {
        self.fade_running = false;
        self.fade_start = None;
    }

    fn current_opacity(&mut self, window: &Window, cx: &Context<Self>) -> f32 {
        if !self.fade_running {
            return 1.0;
        }
        let Some(start) = self.fade_start else {
            self.fade_running = false;
            return 1.0;
        };
        let duration = cx.theme().duration(NOTIFICATION.fade_ms);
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

impl Render for NotificationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity = self.current_opacity(window, cx);
        let copy_fade = cx.theme().duration(COPY_FEEDBACK_MS);
        let copied = self
            .fade_start
            .filter(|_| cx.theme().animations_enabled(cx) && !copy_fade.is_zero())
            .map_or(1.0, |start| {
                (start.elapsed().as_secs_f32() / copy_fade.as_secs_f32()).min(1.0)
            });
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let bg = if high_contrast {
            theme.palette.overlay
        } else {
            core_color_to_rgba(self.gradient.base)
        };
        let border_color = theme.palette.overlay_border;
        let border_width: Pixels = if high_contrast {
            NOTIFICATION.contrast_border
        } else {
            px(0.0)
        };
        let text_color = theme.palette.text;
        let font_family = theme.typography.family.clone();
        let font_size = theme.scale_font(NOTIFICATION.font_size);
        let pad_x = NOTIFICATION.padding + NOTIFICATION.label_margin;
        let pad_y = NOTIFICATION.padding;

        div()
            .id("browser-notification")
            .role(gpui::Role::Status)
            .aria_label(self.text.clone())
            .size_full()
            .min_h(NOTIFICATION.height)
            .flex()
            .items_center()
            .px(pad_x)
            .py(pad_y)
            .rounded(
                cx.theme()
                    .corner(|corners| corners.toast, NOTIFICATION.radius),
            )
            .bg(bg)
            .when(high_contrast, |el| {
                el.border(border_width).border_color(border_color)
            })
            .opacity(opacity)
            .font_family(font_family)
            .text_size(font_size)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(text_color)
            .when(self.copied, |row| {
                let size = theme.spacing.icon_size;
                row.child(
                    div()
                        .relative()
                        .flex_none()
                        .size(size)
                        .mr(NOTIFICATION.label_margin)
                        .when(copied < 1.0, |el| {
                            el.child(
                                div().absolute().inset_0().opacity(1.0 - copied).child(
                                    IconView::new(IconRole::Copy).color(text_color).size(size),
                                ),
                            )
                        })
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(copied)
                                .child(IconView::new(IconRole::Check).color(text_color).size(size)),
                        ),
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(self.text.clone()))
            .when_some(self.share.clone(), |root, share| {
                let radius = theme.resolve_radius(theme.radii.button);
                root.child(
                    div()
                        .id("notification-share-link")
                        .role(gpui::Role::Button)
                        .aria_label(kr_i18n::t!("notification-share-link"))
                        .flex_none()
                        .h_full()
                        .px(NOTIFICATION.label_margin)
                        .flex()
                        .items_center()
                        .gap(theme.spacing.button_margin)
                        .relative()
                        .rounded(radius)
                        .child(HoverFill::button(theme.palette.button_hover, radius))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, _, cx| {
                            let share = share.clone();
                            cx.defer(move |cx| share(cx));
                        })
                        .child(
                            IconView::new(IconRole::Share)
                                .size(theme.spacing.icon_size)
                                .color(text_color),
                        )
                        .child(kr_i18n::t!("notification-share-link")),
                )
            })
    }
}

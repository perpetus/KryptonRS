//! Anchored permission prompt card view (`permission_prompt.cpp:30-325`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{Context, FocusHandle, KeyDownEvent, Render, SharedString, WeakEntity, Window, div, px};
use kr_core::{
    core::geometry::Rect,
    model::{
        appearance::MenuMaterialKind,
        browser_tools::{PermissionDecision, PermissionKind},
    },
};
use kr_ui::{
    ActiveTheme as _, Icon, IconButton, IconRole, IconView,
    tokens::{
        menus::{APP_MENU, MENU},
        settings::BROWSER_TOOLS,
    },
};

use crate::{
    Browser, ShellHost, ShellSession,
    browser_tools::icons::permission_icon_role,
    chrome::popup_backdrop::{
        PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
    },
    host::forward_unhandled_root_key,
};

struct PromptSnapshot {
    id: u64,
    origin: SharedString,
    embedding_origin: SharedString,
    message: SharedString,
    requests: Vec<(PermissionKind, SharedString)>,
    allow_once: bool,
    allow_always: bool,
}

/// Interactive anchored permission prompt card rendered inside a grabbing
/// `WindowKind::AnchoredPopup`.
pub(super) struct PermissionPromptView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    block_focus: FocusHandle,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    snapshot: Option<PromptSnapshot>,
}

impl PermissionPromptView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        frame: Rect,
        allow_close: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let block_focus = cx.focus_handle();
        window.on_window_should_close(cx, move |_, _| allow_close.get());
        let scale = window.scale_factor();
        let backdrop = attach_popup_backdrop(window, backdrop_spec(frame, scale), cx);
        if let Some(handle) = backdrop.as_ref() {
            let weak = cx.entity().downgrade();
            handle.set_on_change(Box::new(move |cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            }));
        }
        let mut this = Self {
            session,
            browser,
            host,
            block_focus,
            backdrop,
            snapshot: None,
        };
        this.sync_from_session(frame, window, cx);
        // Initial focus lands on "Don't allow", matching `permission_prompt.cpp:126`.
        window.focus(&this.block_focus, cx);
        this
    }

    pub(super) fn prepare_hidden(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        cx.notify();
    }

    pub(super) fn sync_from_session(
        &mut self,
        frame: Rect,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.backdrop.as_ref() {
            let scale = window.scale_factor();
            handle.set_content_rect(content_rect_px(frame, scale), scale);
        }
        let Some(session_entity) = self.session.upgrade() else {
            self.snapshot = None;
            return;
        };
        let guard = session_entity.read(cx);
        let Some(prompt) = guard.store().permissions().prompt() else {
            self.snapshot = None;
            cx.notify();
            return;
        };
        self.snapshot = Some(PromptSnapshot {
            id: prompt.id,
            origin: SharedString::from(prompt.origin.clone()),
            embedding_origin: SharedString::from(prompt.embedding_origin.clone()),
            message: SharedString::from(prompt.message.clone()),
            requests: prompt
                .requests
                .iter()
                .map(|req| (req.kind, SharedString::from(req.label.clone())))
                .collect(),
            allow_once: prompt.allow_once,
            allow_always: prompt.allow_always,
        });
        cx.notify();
    }

    fn decide(&self, decision: PermissionDecision, cx: &mut Context<Self>) {
        let Some(request_id) = self.snapshot.as_ref().map(|snap| snap.id) else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        let session = self.session.clone();
        cx.defer(move |cx| {
            if let Some(session_entity) = session.upgrade() {
                session_entity.update(cx, |session, cx| {
                    session.dismiss_permission_prompt(request_id, cx);
                });
            }
            browser.respond_to_permission_prompt(request_id, decision, cx);
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.decide(PermissionDecision::Dismiss, cx);
            cx.stop_propagation();
            return;
        }
        forward_unhandled_root_key(self.host.as_ref(), event, false, false, cx);
    }
}

impl Render for PermissionPromptView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snap) = self.snapshot.as_ref() else {
            return div()
                .id("permission-prompt-empty")
                .size_full()
                .into_any_element();
        };

        let theme = cx.theme();
        let expects_backdrop = !theme.system.high_contrast
            && self
                .backdrop
                .as_ref()
                .is_some_and(|handle| handle.expects_backdrop(cx));
        let card_bg = if expects_backdrop {
            gpui::transparent_black().into()
        } else {
            theme.palette.overlay
        };
        let border_color = theme.palette.overlay_border;
        let text_color = theme.palette.text;
        let muted_color = theme.palette.text_muted;
        let icon_color = theme.palette.icon;
        let pill_bg = theme.palette.pill;
        let pill_hover = theme.palette.pill_hover;
        let accent_bg = theme
            .system
            .accent
            .unwrap_or(theme.palette.favorite_active_border);
        let font_family = theme.typography.family.clone();
        let size_body = theme.scale_font(theme.typography.size);
        let size_small = theme.scale_font(theme.typography.size_small);

        let show_embedding =
            !snap.embedding_origin.is_empty() && snap.embedding_origin != snap.origin;
        let primary_once = snap.allow_once;

        let action_button = |id: &'static str,
                             label: String,
                             decision: PermissionDecision,
                             primary: bool,
                             focus: Option<&FocusHandle>,
                             cx: &mut Context<Self>| {
            let bg = if primary { accent_bg } else { pill_bg };
            let fg = text_color;
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(label.clone())
                .when_some(focus, InteractiveElement::track_focus)
                .w_full()
                .py(APP_MENU.control_padding_block)
                .px(BROWSER_TOOLS.gap)
                .rounded(MENU.radius)
                .border(MENU.border_width)
                .border_color(border_color)
                .bg(bg)
                .hover(move |s| s.bg(pill_hover))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(size_body)
                .text_color(fg)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.decide(decision, cx);
                }))
                .child(label)
        };

        let close_label = kr_i18n::t!("browser-tools-close-permission-request");
        let title_label = kr_i18n::t!("browser-tools-permission-prompt-title");
        let embedded_label = kr_i18n::t!("browser-tools-embedded-origin");
        let allow_once_label = kr_i18n::t!("browser-tools-allow-once");
        let allow_always_label = kr_i18n::t!("browser-tools-allow-always");
        let block_label = kr_i18n::t!("browser-tools-block-request");
        let block_focus = self.block_focus.clone();

        let requests = snap
            .requests
            .iter()
            .enumerate()
            .map(|(index, (kind, label))| {
                div()
                    .id(("permission-request-row", index))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(BROWSER_TOOLS.gap)
                    .child(
                        div()
                            .w(BROWSER_TOOLS.permission_icon_width)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                IconView::new(Icon::Role(permission_icon_role(*kind)))
                                    .size(BROWSER_TOOLS.prompt_icon_size)
                                    .color(icon_color),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(size_body)
                            .text_color(text_color)
                            .child(label.clone()),
                    )
            });

        div()
            .id("permission-prompt-card")
            .role(gpui::Role::Dialog)
            .aria_label(snap.origin.clone())
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .p(BROWSER_TOOLS.prompt_padding)
            .rounded(BROWSER_TOOLS.prompt_radius)
            .bg(card_bg)
            .border(MENU.border_width)
            .border_color(border_color)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(BROWSER_TOOLS.gap)
            .font_family(font_family)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(BROWSER_TOOLS.gap)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(size_body)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(text_color)
                                    .child(snap.origin.clone()),
                            )
                            .child(
                                div()
                                    .text_size(size_small)
                                    .text_color(muted_color)
                                    .child(title_label),
                            ),
                    )
                    .child(
                        IconButton::new(
                            "permission-prompt-close",
                            Icon::Role(IconRole::Close),
                            close_label,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.decide(PermissionDecision::Dismiss, cx);
                        })),
                    ),
            )
            .when(show_embedding, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(size_small)
                                .text_color(muted_color)
                                .child(embedded_label),
                        )
                        .child(
                            div()
                                .text_size(size_small)
                                .text_color(muted_color)
                                .child(snap.embedding_origin.clone()),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(BROWSER_TOOLS.gap)
                    .children(requests),
            )
            .when(!snap.message.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(size_small)
                        .text_color(muted_color)
                        .child(snap.message.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(BROWSER_TOOLS.gap)
                    .when(snap.allow_once, |actions| {
                        actions.child(action_button(
                            "permission-allow-once",
                            allow_once_label.to_string(),
                            PermissionDecision::AllowOnce,
                            primary_once,
                            None,
                            cx,
                        ))
                    })
                    .when(snap.allow_always, |actions| {
                        actions.child(action_button(
                            "permission-allow-always",
                            allow_always_label.to_string(),
                            PermissionDecision::AllowAlways,
                            !primary_once,
                            None,
                            cx,
                        ))
                    })
                    .child(action_button(
                        "permission-block",
                        block_label.to_string(),
                        PermissionDecision::Block,
                        false,
                        Some(&block_focus),
                        cx,
                    )),
            )
            .into_any_element()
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
        reason = "scaled popup bounds fit i32 pixels"
    )]
    PopupBackdropRectPx {
        x_px: 0,
        y_px: 0,
        width_px: (rect.width * s).round().max(1.0) as i32,
        height_px: (rect.height * s).round().max(1.0) as i32,
    }
}

fn backdrop_spec(rect: Rect, scale: f32) -> PopupBackdropSpec {
    PopupBackdropSpec {
        material: MenuMaterialKind::Default,
        corner_radius_dip: f32::from(BROWSER_TOOLS.prompt_radius),
        border_thickness_dip: f32::from(MENU.border_width),
        content_rect: content_rect_px(rect, scale),
    }
}

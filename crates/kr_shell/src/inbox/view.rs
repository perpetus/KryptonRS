//! The inbox panel's card: an offer, a short message or the unread mail.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, FontWeight, MouseButton, ObjectFit, Pixels, Render,
    RenderImage, Rgba, Role, ScrollHandle, SharedString, WeakEntity, Window, canvas, div, img,
    point, px, relative, size, transformed, transparent_black,
};
use kr_core::{
    core::geometry::Rect,
    layout::inbox_panel::InboxPanelPlacement,
    model::{
        appearance::MenuMaterialKind,
        glass::GlassRole,
        inbox::{InboxCommand, InboxMessage, InboxPreview, InboxStatus},
    },
    presentation::theme::present_theme,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, PopupShadowCache, PopupShadowDepth,
    PopupShadowInsets, PopupShadowSpec, Theme, popup_entrance::AnchoredEntrance,
    tokens::inbox::INBOX_PANEL,
};

use crate::{
    ShellHost, ShellSession,
    chrome::{
        popup_backdrop::{
            PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
        },
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
    session::inbox::{MailAge, mail_age},
    settings::style::accent_ink_of,
};

use super::{InboxHost, card_place::card_place};

const SHADOW_DEPTH: PopupShadowDepth = PopupShadowDepth::Medium { tier: 0 };

/// The popup window around the room the card may use.
#[derive(Clone, Copy, Debug)]
pub(super) struct PanelFrame {
    placement: InboxPanelPlacement,
    anchor: Rect,
    insets: PopupShadowInsets,
    show_shadows: bool,
}

impl PanelFrame {
    pub(super) fn new(placement: InboxPanelPlacement, anchor: Rect, scale: f32, cx: &App) -> Self {
        let theme = cx.theme();
        let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
        let insets = if show_shadows {
            PopupShadowInsets::for_depth(SHADOW_DEPTH, scale.max(0.5))
        } else {
            PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale.max(0.5),
            }
        };
        Self {
            placement,
            anchor,
            insets,
            show_shadows,
        }
    }

    /// The window with its shadow margins, in frame-client DIPs.
    pub(super) fn window_bounds(&self) -> Rect {
        let room = self.placement.bounds;
        let (left, top) = self.margin();
        Rect {
            x: room.x - left,
            y: room.y - top,
            width: room.width + left + f32::from(self.insets.right_dip()),
            height: room.height + top + f32::from(self.insets.bottom_dip()),
        }
    }

    fn margin(&self) -> (f32, f32) {
        (self.insets.left_dip().into(), self.insets.top_dip().into())
    }

    /// The tab inside the window, for the entrance.
    fn local_anchor(&self) -> Bounds<Pixels> {
        let window = self.window_bounds();
        Bounds::new(
            point(px(self.anchor.x - window.x), px(self.anchor.y - window.y)),
            size(px(self.anchor.width), px(self.anchor.height)),
        )
    }
}

/// One row of mail, ready to draw.
struct MailRow {
    id: SharedString,
    sender: SharedString,
    age: Option<SharedString>,
    subject: SharedString,
    snippet: SharedString,
}

impl MailRow {
    fn new(message: &InboxMessage) -> Self {
        Self {
            id: message.id.clone().into(),
            sender: message.sender.clone().into(),
            age: mail_age(message.time_ms).map(|age| match age {
                MailAge::Minutes(count) => t!("inbox-age-minutes", count = count),
                MailAge::Hours(count) => t!("inbox-age-hours", count = count),
                MailAge::Days(count) => t!("inbox-age-days", count = count),
            }),
            subject: if message.subject.is_empty() {
                t!("inbox-no-subject")
            } else {
                message.subject.clone().into()
            },
            snippet: message.snippet.clone().into(),
        }
    }
}

enum Content {
    Hidden,
    Offer {
        text: SharedString,
        icon: Option<Arc<RenderImage>>,
    },
    Message {
        text: SharedString,
        button: Option<(SharedString, InboxCommand)>,
        /// Whether the button is the obvious next step.
        prominent: bool,
    },
    Mail(Vec<MailRow>),
}

impl Content {
    fn new(preview: Option<&InboxPreview>, icon: Option<Arc<RenderImage>>) -> Self {
        let message = |text| Self::Message {
            text,
            button: None,
            prominent: false,
        };
        let Some(preview) = preview else {
            return message(t!("inbox-loading"));
        };
        let provider = preview.provider.as_str();
        if preview.status == InboxStatus::Offer {
            return Self::Offer {
                text: t!("inbox-offer", provider = provider),
                icon,
            };
        }
        if !preview.messages.is_empty() {
            return Self::Mail(preview.messages.iter().map(MailRow::new).collect());
        }
        match preview.status {
            InboxStatus::Offer | InboxStatus::Loading => message(t!("inbox-loading")),
            InboxStatus::Ready => message(t!("inbox-empty")),
            InboxStatus::SignIn => Self::Message {
                text: t!("inbox-sign-in", provider = provider),
                button: Some((
                    t!("inbox-open", provider = provider),
                    InboxCommand::OpenInbox,
                )),
                prominent: true,
            },
            InboxStatus::Failed => Self::Message {
                text: t!("inbox-failed", provider = provider),
                button: Some((t!("inbox-retry"), InboxCommand::Refresh)),
                prominent: false,
            },
        }
    }
}

/// Content of the retained popup window.
pub(super) struct InboxView {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    panel: WeakEntity<InboxHost>,
    /// The card in frame-client DIPs, shared with the host's pointer checks.
    card: Rc<Cell<Rect>>,
    frame: PanelFrame,
    content: Content,
    /// Mail was read with the user's agreement, so the actions make sense.
    enabled: bool,
    material: MenuMaterialKind,
    rtl: bool,
    backdrop: Option<Rc<dyn PopupBackdropHandle>>,
    backdrop_spec: Option<PopupBackdropSpec>,
    entrance: AnchoredEntrance,
    scroll: ScrollHandle,
    options_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl InboxView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        panel: WeakEntity<InboxHost>,
        card: Rc<Cell<Rect>>,
        frame: PanelFrame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            session,
            host,
            panel,
            card,
            frame,
            content: Content::Hidden,
            enabled: false,
            material: MenuMaterialKind::Default,
            rtl: false,
            backdrop: None,
            backdrop_spec: None,
            entrance: AnchoredEntrance::default(),
            scroll: ScrollHandle::new(),
            options_bounds: Rc::default(),
        };
        this.sync(frame, cx);
        let spec = this.backdrop_spec(cx);
        this.backdrop = attach_popup_backdrop(window, spec, cx).map(Rc::from);
        this.backdrop_spec = Some(spec);
        if let Some(backdrop) = &this.backdrop {
            let weak = cx.weak_entity();
            backdrop.set_on_change(Box::new(move |cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            }));
        }
        this
    }

    pub(super) fn sync(&mut self, frame: PanelFrame, cx: &mut Context<Self>) {
        self.frame = frame;
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let guard = session.read(cx);
        let store = guard.store();
        let Some(open) = store.inbox().open() else {
            return;
        };
        let icon = store
            .tabs()
            .find(open.tab)
            .and_then(|tab| tab.favicon)
            .and_then(|icon| guard.resolve_image(icon));
        self.content = Content::new(open.preview.as_ref(), icon);
        self.enabled = open
            .preview
            .as_ref()
            .is_some_and(|preview| preview.status != InboxStatus::Offer);
        self.rtl = store.window().right_to_left;
        self.material = present_theme(
            store.window(),
            store.settings().appearance(),
            store.workspaces(),
            guard.active_workspace_theme(),
        )
        .menu_material;
        let spec = self.backdrop_spec(cx);
        if let Some(backdrop) = &self.backdrop
            && self.backdrop_spec != Some(spec)
        {
            backdrop.set_spec(spec, cx);
            self.backdrop_spec = Some(spec);
        }
        cx.notify();
    }

    pub(super) fn prepare_shown(&mut self, window: &mut Window, cx: &Context<Self>) {
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        let room = self.frame.window_bounds();
        let bounds = Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(room.width), px(room.height)),
        );
        let entrance = self.entrance.start(
            Some(self.frame.local_anchor()),
            bounds,
            self.frame.placement.centered,
            cx,
        );
        if let (Some(entrance), Some(backdrop)) = (entrance, self.live_backdrop(cx))
            && !backdrop.play_anchor_entrance(entrance)
        {
            self.entrance.stop();
        }
        window.refresh();
    }

    pub(super) fn play_exit(&self, window: &Window, cx: &App) {
        let window_bounds = self.frame.window_bounds();
        let card = self.card.get();
        crate::chrome::anchored_exit::play(
            window,
            Bounds::new(
                point(px(card.x - window_bounds.x), px(card.y - window_bounds.y)),
                size(px(card.width), px(card.height)),
            ),
            self.rtl,
            self.material,
            self.backdrop.as_deref(),
            cx,
        );
    }

    /// Drops the mail with the hidden panel.
    pub(super) fn prepare_hidden(&mut self, cx: &mut Context<Self>) {
        self.entrance.stop();
        if let Some(backdrop) = &self.backdrop {
            backdrop.stop_anchor_entrance();
        }
        self.content = Content::Hidden;
        self.card.set(Rect::default());
        tooltip_dismiss(cx);
        cx.notify();
    }

    fn live_backdrop(&self, cx: &App) -> Option<&Rc<dyn PopupBackdropHandle>> {
        self.backdrop
            .as_ref()
            .filter(|backdrop| !cx.theme().system.high_contrast && backdrop.expects_backdrop(cx))
    }

    fn backdrop_spec(&self, cx: &App) -> PopupBackdropSpec {
        let room = self.frame.placement.bounds;
        let (left, top) = self.frame.margin();
        PopupBackdropSpec {
            material: self.material,
            glass: GlassRole::Menu,
            corner_radius_dip: cx
                .theme()
                .resolve_radius(cx.theme().sizes.menu.radius)
                .into(),
            border_thickness_dip: cx.theme().sizes.menu.border_width.into(),
            content_rect: rect_px(
                Rect {
                    x: left,
                    y: top,
                    ..room
                },
                self.frame.insets.scale_factor,
            ),
        }
    }

    fn run(&self, command: InboxCommand, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| session.run_inbox_command(command, cx)));
        });
    }

    fn text_button(
        id: &'static str,
        label: SharedString,
        prominent: bool,
        command: InboxCommand,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (fill, ink) = if prominent {
            (theme.accent, accent_ink_of(theme))
        } else {
            (transparent_black().into(), theme.palette.text)
        };
        let hover = theme.palette.button_hover;
        let pressed = theme.palette.button_pressed;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .justify_center()
            .px(INBOX_PANEL.button_padding)
            .py(if prominent {
                INBOX_PANEL.button_padding
            } else {
                INBOX_PANEL.quiet_button_padding_block
            })
            .rounded(theme.resolve_radius(theme.radii.button))
            .bg(fill)
            .text_color(ink)
            .text_size(theme.scale_font(INBOX_PANEL.message_text_size))
            .map(|button| {
                if prominent {
                    button.hover(|style| style.opacity(INBOX_PANEL.button_hover_opacity))
                } else {
                    button
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                }
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, _, cx| this.run(command.clone(), cx)))
            .child(label)
    }

    fn render_message(
        &self,
        text: &SharedString,
        button: Option<&(SharedString, InboxCommand)>,
        prominent: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let actions = 2.0 * INBOX_PANEL.action_size + INBOX_PANEL.action_gap;
        div()
            .flex()
            .flex_col()
            .gap(INBOX_PANEL.message_gap)
            .p(INBOX_PANEL.message_padding)
            .map(|message| {
                if self.enabled {
                    // Beside the floating actions.
                    message
                        .items_start()
                        .justify_center()
                        .min_h(INBOX_PANEL.action_size + 2.0 * INBOX_PANEL.action_inset)
                        .pr(actions + INBOX_PANEL.message_padding)
                } else {
                    message.items_center().text_center()
                }
            })
            .child(message_text(text.clone(), cx.theme()))
            .children(button.map(|(label, command)| {
                Self::text_button(
                    "inbox-message-action",
                    label.clone(),
                    prominent,
                    command.clone(),
                    cx,
                )
            }))
            .into_any_element()
    }

    fn render_offer(
        text: &SharedString,
        icon: Option<&Arc<RenderImage>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .children(icon.map(|icon| {
                img(Arc::clone(icon))
                    .size(INBOX_PANEL.message_icon_size)
                    .mt(INBOX_PANEL.message_icon_margin)
                    .rounded(INBOX_PANEL.message_icon_radius)
                    .object_fit(ObjectFit::Contain)
            }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .gap(INBOX_PANEL.message_gap)
                    .p(INBOX_PANEL.message_padding)
                    .child(message_text(text.clone(), cx.theme()))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(INBOX_PANEL.button_gap)
                            .child(Self::text_button(
                                "inbox-dismiss",
                                t!("inbox-dismiss"),
                                false,
                                InboxCommand::Disable,
                                cx,
                            ))
                            .child(Self::text_button(
                                "inbox-enable",
                                t!("inbox-enable"),
                                true,
                                InboxCommand::Enable,
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn render_mail(&self, rows: &[MailRow], cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let text = theme.palette.text;
        let divider = with_alpha(text, INBOX_PANEL.mail_divider_alpha);
        let hover = with_alpha(text, INBOX_PANEL.mail_hover_alpha);
        let sender_size = theme.scale_font(INBOX_PANEL.mail_sender_size);
        let subject_size = theme.scale_font(INBOX_PANEL.mail_subject_size);
        let detail_size = theme.scale_font(INBOX_PANEL.mail_detail_size);
        let last = rows.len().saturating_sub(1);
        div()
            .id("inbox-mail")
            .role(Role::List)
            .w_full()
            .max_h(INBOX_PANEL.list_max_height)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows.iter().enumerate().map(|(index, row)| {
                let id = row.id.clone();
                div()
                    .id(("inbox-message", index))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "{}, {}",
                        row.sender, row.subject
                    )))
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(INBOX_PANEL.mail_gap)
                    .px(INBOX_PANEL.mail_padding_inline)
                    .py(INBOX_PANEL.mail_padding_block)
                    .when(index != last, |el| el.border_b_1().border_color(divider))
                    .hover(move |style| style.bg(hover))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let command = if id.is_empty() {
                            InboxCommand::OpenInbox
                        } else {
                            InboxCommand::OpenMessage(id.to_string())
                        };
                        this.run(command, cx);
                    }))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_baseline()
                            .gap(INBOX_PANEL.mail_header_gap)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(sender_size)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(row.sender.clone()),
                            )
                            .children(row.age.clone().map(|age| {
                                div()
                                    .flex_none()
                                    .text_size(detail_size)
                                    .opacity(INBOX_PANEL.mail_age_opacity)
                                    .child(age)
                            })),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(subject_size)
                            .child(row.subject.clone()),
                    )
                    .when(!row.snippet.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .line_clamp(INBOX_PANEL.mail_snippet_lines)
                                .text_ellipsis()
                                .text_size(detail_size)
                                .line_height(relative(INBOX_PANEL.mail_snippet_line_height))
                                .opacity(INBOX_PANEL.mail_snippet_opacity)
                                .child(row.snippet.clone()),
                        )
                    })
            }))
            .into_any_element()
    }

    /// The round buttons floating over the bottom corner.
    fn render_actions(&self, cx: &Context<Self>) -> impl IntoElement {
        let options_bounds = Rc::clone(&self.options_bounds);
        div()
            .absolute()
            .right(INBOX_PANEL.action_inset)
            .bottom(INBOX_PANEL.action_inset)
            .flex()
            .gap(INBOX_PANEL.action_gap)
            .child(
                self.action(
                    "inbox-options",
                    IconRole::More,
                    t!("inbox-options"),
                    false,
                    cx,
                )
                .child(
                    canvas(
                        move |bounds, window, _| {
                            options_bounds.set(window.visual_bounds(bounds));
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_options(cx))),
            )
            .child(
                self.action(
                    "inbox-compose",
                    IconRole::Compose,
                    t!("inbox-compose"),
                    true,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.run(InboxCommand::Compose, cx))),
            )
    }

    fn action(
        &self,
        id: &'static str,
        icon: IconRole,
        label: SharedString,
        prominent: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        let (fill, ink, border) = if prominent {
            let accent = theme.accent;
            (accent, accent_ink_of(theme), accent)
        } else {
            (theme.menu.background, theme.palette.text, theme.menu.border)
        };
        let hover = theme.palette.pill_hover;
        let host = Rc::clone(&self.host);
        let tooltip = label.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(INBOX_PANEL.action_size)
            .rounded_full()
            .border(theme.sizes.menu.border_width)
            .border_color(border)
            .bg(fill)
            .map(|button| {
                if prominent {
                    button.hover(|style| style.opacity(INBOX_PANEL.button_hover_opacity))
                } else {
                    button.hover(move |style| style.bg(hover))
                }
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                tooltip_dismiss(cx);
            })
            .on_hover(move |&hovered, window, cx| {
                if hovered {
                    tooltip_hover(id.into(), tooltip.clone(), Rc::clone(&host), window, cx);
                } else {
                    tooltip_leave(&id.into(), cx);
                }
            })
            .child(
                IconView::new(Icon::Role(icon))
                    .size(INBOX_PANEL.action_icon_size)
                    .color(ink)
                    .surface(IconSurface::Menu),
            )
    }

    fn open_options(&self, cx: &mut Context<Self>) {
        let window = self.frame.window_bounds();
        let button = self.options_bounds.get();
        let anchor = Rect {
            x: window.x + f32::from(button.origin.x),
            y: window.y + f32::from(button.origin.y),
            width: button.size.width.into(),
            height: button.size.height.into(),
        };
        let session = self.session.clone();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| session.request_inbox_menu(anchor, cx)));
        });
    }
}

impl Render for InboxView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.entrance.settle_if_disabled(cx)
            && let Some(backdrop) = &self.backdrop
        {
            backdrop.stop_anchor_entrance();
        }
        let body = match &self.content {
            Content::Hidden => return div().into_any_element(),
            Content::Offer { text, icon } => Self::render_offer(text, icon.as_ref(), cx),
            Content::Message {
                text,
                button,
                prominent,
            } => self.render_message(text, button.as_ref(), *prominent, cx),
            Content::Mail(rows) => self.render_mail(rows, cx),
        };
        let frame = self.frame;
        let shadow = frame
            .show_shadows
            .then(|| {
                let theme = cx.theme();
                let spec = PopupShadowSpec {
                    depth: SHADOW_DEPTH,
                    corner_radius_dip: theme.resolve_radius(theme.sizes.menu.radius).into(),
                    appearance: theme.appearance,
                    scale_factor: window.scale_factor(),
                };
                let weak = cx.weak_entity();
                PopupShadowCache::get_or_request(spec, cx, move |cx| {
                    drop(weak.update(cx, |_, cx| cx.notify()));
                })
            })
            .flatten();
        let theme = cx.theme();
        let fill: Rgba = if self.live_backdrop(cx).is_some() {
            transparent_black().into()
        } else {
            theme.menu.background
        };
        let card = div()
            .id("inbox-panel")
            .role(Role::Dialog)
            .relative()
            .w(px(frame.placement.bounds.width))
            .max_h(px(frame.placement.bounds.height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme.resolve_radius(theme.sizes.menu.radius))
            .border(theme.sizes.menu.border_width)
            .border_color(theme.menu.border)
            .bg(fill)
            .shadow(theme.surface_shadows(Vec::new()))
            .text_color(theme.palette.text)
            .font_family(theme.typography.family.clone())
            .on_hover(cx.listener(|this, &hovered, _, cx| {
                let panel = this.panel.clone();
                cx.defer(move |cx| {
                    drop(panel.update(cx, |panel, cx| panel.hover_panel(hovered, cx)));
                });
            }))
            .child(body)
            .when(self.enabled, |card| card.child(self.render_actions(cx)));
        let (left, top) = frame.margin();
        let (right, bottom) = (frame.insets.right_dip(), frame.insets.bottom_dip());
        let framed = div()
            .relative()
            .flex_none()
            .pl(px(left))
            .pt(px(top))
            .pr(right)
            .pb(bottom)
            .children(shadow.map(|grid| div().absolute().inset_0().child(grid.render_layer())))
            .child(card);

        let origin = frame.window_bounds();
        let margin_block = top + f32::from(bottom);
        let shared_card = Rc::clone(&self.card);
        let backdrop = self.backdrop.clone();
        let placed = card_place(
            framed,
            move |height| {
                let card = f32::from(height) - margin_block;
                px(frame.placement.card_top(card) - frame.placement.bounds.y)
            },
            move |framed, window, _| {
                let card = Bounds::new(
                    framed.origin + point(px(left), px(top)),
                    size(
                        framed.size.width - px(left) - right,
                        framed.size.height - px(margin_block),
                    ),
                );
                let local = Rect {
                    x: card.origin.x.into(),
                    y: card.origin.y.into(),
                    width: card.size.width.into(),
                    height: card.size.height.into(),
                };
                window.set_anchored_popup_hit_bounds(Some(card));
                if let Some(backdrop) = &backdrop {
                    let scale = window.scale_factor();
                    backdrop.set_content_rect(rect_px(local, scale), scale);
                }
                shared_card.set(Rect {
                    x: origin.x + local.x,
                    y: origin.y + local.y,
                    ..local
                });
            },
        );
        let layer = Bounds::new(point(px(0.0), px(0.0)), window.viewport_size());
        match self.entrance.sample(layer, window, cx) {
            Some(sample) => transformed(placed, sample.transform).into_any_element(),
            None => placed.into_any_element(),
        }
    }
}

fn message_text(text: SharedString, theme: &Theme) -> impl IntoElement {
    div()
        .text_size(theme.scale_font(INBOX_PANEL.message_text_size))
        .line_height(relative(INBOX_PANEL.message_line_height))
        .opacity(INBOX_PANEL.message_opacity)
        .child(text)
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: color.a * alpha,
        ..color
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "scaled popup bounds fit i32 pixels"
)]
fn rect_px(rect: Rect, scale: f32) -> PopupBackdropRectPx {
    PopupBackdropRectPx {
        x_px: (rect.x * scale).round() as i32,
        y_px: (rect.y * scale).round() as i32,
        width_px: ((rect.width * scale).round() as i32).max(1),
        height_px: ((rect.height * scale).round() as i32).max(1),
    }
}

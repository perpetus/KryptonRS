//! Inline address bar pill (`chrome_header.cpp:267-324, 417-426, 581-594, 1188-1204`).
//!
//! Displays the security-level icon (`Search`, `Lock`, `Info` in FixedFluent),
//! localized placeholder or URL text whose tail fades where the field clips it, and
//! dispatches click intents to open the address/command bar or security menu.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, IntoElement, LineLayout, Pixels, RenderOnce, Rgba, Role,
    SharedString, Window, div, px,
};
use kr_core::model::navigation::SecurityLevel;
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FadeText, FocusStop, Icon, IconArtwork, IconButton, IconRole, IconSurface,
    composition_layer::CompositionLayer, tokens::chrome::SINGLE_SIDEBAR,
};

use crate::address::{
    progress::{AddressProgressState, AddressProgressView},
    progress_native::{self, RetainedProgress},
    text_shine,
};

/// Click callback for pill or security icon activation.
type EditHandler = Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static>;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Resolved visual colours for the inline address pill (either standard chrome
/// ink or a seamless page-matched palette).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AddressPillColors {
    pub(crate) fill: Rgba,
    pub(crate) text: Rgba,
    pub(crate) muted: Rgba,
    pub(crate) icon: Rgba,
    pub(crate) surface: IconSurface,
}

/// Inline address bar pill rendered inside either the top toolbar or the
/// single-sidebar address row.
#[derive(IntoElement)]
pub(crate) struct AddressPill {
    display_text: SharedString,
    /// The shaped text with its expected three- and four-character widths.
    display_line: (Arc<LineLayout>, f32, f32),
    is_placeholder: bool,
    security: SecurityLevel,
    show_site_security: bool,
    single_sidebar: bool,
    height: Pixels,
    colors: AddressPillColors,
    on_activate: Option<ClickHandler>,
    on_edit: Option<EditHandler>,
    on_security: Option<ClickHandler>,
    caption_probe: Option<AnyElement>,
    security_probe: Option<AnyElement>,
    actions: Vec<AnyElement>,
    progress: Option<Entity<AddressProgressState>>,
}

impl AddressPill {
    pub(crate) fn new(
        display_text: SharedString,
        display_line: (Arc<LineLayout>, f32, f32),
        is_placeholder: bool,
        security: SecurityLevel,
        height: Pixels,
        colors: AddressPillColors,
    ) -> Self {
        Self {
            display_text,
            display_line,
            is_placeholder,
            security,
            show_site_security: true,
            single_sidebar: false,
            height,
            colors,
            on_activate: None,
            on_edit: None,
            on_security: None,
            caption_probe: None,
            security_probe: None,
            actions: Vec::new(),
            progress: None,
        }
    }

    pub(crate) const fn show_security(mut self, show: bool) -> Self {
        self.show_site_security = show;
        self
    }

    pub(crate) const fn single_sidebar(mut self, single: bool) -> Self {
        self.single_sidebar = single;
        self
    }

    pub(crate) fn on_activate(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_edit(
        mut self,
        handler: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_edit = Some(Box::new(handler));
        self
    }

    pub(crate) fn on_security(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_security = Some(Box::new(handler));
        self
    }

    pub(crate) fn caption_probe(mut self, probe: AnyElement) -> Self {
        self.caption_probe = Some(probe);
        self
    }

    pub(crate) fn security_probe(mut self, probe: AnyElement) -> Self {
        self.security_probe = Some(probe);
        self
    }

    pub(crate) fn progress(mut self, progress: Entity<AddressProgressState>) -> Self {
        self.progress = Some(progress);
        self
    }

    pub(crate) fn actions(mut self, actions: Vec<AnyElement>) -> Self {
        self.actions = actions;
        self
    }
}

/// Maps `SecurityLevel` to its exact icon role (`chrome_header.cpp:1188-1191`).
#[must_use]
pub(crate) const fn security_icon_role(level: SecurityLevel) -> IconRole {
    match level {
        SecurityLevel::None => IconRole::Search,
        SecurityLevel::Secure => IconRole::Lock,
        SecurityLevel::Info | SecurityLevel::Warning | SecurityLevel::Dangerous => IconRole::Info,
    }
}

impl RenderOnce for AddressPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let edge_light = theme.control_shadows();
        let outer_pad = if self.single_sidebar {
            SINGLE_SIDEBAR.address_input_padding
        } else {
            theme.spacing.field_padding
        };
        let block_pad = if self.single_sidebar {
            SINGLE_SIDEBAR.address_outer_padding
        } else {
            px(0.0)
        };
        let has_actions = !self.actions.is_empty();
        let action_gap = 2.0 * theme.spacing.button_margin;
        let radius = theme.resolve_radius(theme.radii.button);
        let text_color = if self.is_placeholder {
            self.colors.muted
        } else {
            self.colors.text
        };

        let security_role = security_icon_role(self.security);
        let security_probe = self.security_probe;
        let security_button = self.show_site_security.then(|| {
            let btn_size = self.height.min(theme.spacing.button_size);
            let mut btn = IconButton::new(
                "address-security",
                Icon::Role(security_role),
                t!("navigation-site-security"),
            )
            .tab_stop()
            .artwork(IconArtwork::FixedFluent)
            .size(btn_size)
            .icon_size(theme.spacing.icon_size)
            .color(self.colors.icon)
            .surface(self.colors.surface);
            if let Some(handler) = self.on_security {
                btn = btn.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                });
            }
            div()
                .relative()
                .flex_none()
                .size(btn_size)
                .children(security_probe)
                .child(btn)
        });

        let (line, three_chars, four_chars) = self.display_line;
        let font_size = theme.scale_font(theme.typography.size);
        let line_height = (self.height - block_pad * 2.0).max(px(0.0));
        let rtl = self
            .progress
            .as_ref()
            .is_some_and(|state| state.read(cx).right_to_left());
        let text = FadeText::new(
            Arc::clone(&line),
            text_color,
            font_size,
            line_height,
            three_chars,
            four_chars,
        )
        .rtl(rtl);
        let (text, shine_probe) = if let Some(progress) = &self.progress {
            let id = if self.single_sidebar {
                "sidebar-address-shine"
            } else {
                "toolbar-address-shine"
            };
            let muted = FadeText::new(
                line,
                self.colors.muted,
                font_size,
                line_height,
                three_chars,
                four_chars,
            )
            .rtl(rtl);
            let (text, probe) = text_shine::render(
                progress,
                id.into(),
                text_shine::ShineText {
                    normal: text,
                    muted,
                    foreground: text_color,
                    line_height,
                },
                window,
                cx,
            );
            (text, Some(probe))
        } else {
            (text.into_any_element(), None)
        };

        let native = self.progress.as_ref().and_then(|progress| {
            let id = if self.single_sidebar {
                "sidebar-loading-capsule"
            } else {
                "toolbar-loading-capsule"
            };
            progress_native::retain(id.into(), progress, radius, self.single_sidebar, window, cx)
        });
        let fallback = native.is_none();
        let (surface, progress_probe) = native.map_or(
            (None, None),
            |RetainedProgress {
                 foreground,
                 bounds_probe,
             }| (Some(foreground), Some(bounds_probe)),
        );
        let controls_element = div()
            .size_full()
            .flex()
            .items_center()
            .px(outer_pad)
            .py(block_pad)
            .children(security_button)
            .child(
                div()
                    .when_some(self.on_edit, |field, handler| {
                        field.on_mouse_down(gpui::MouseButton::Right, move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx);
                        })
                    })
                    .flex_1()
                    .min_w_0()
                    .when(has_actions, |el| el.pr(outer_pad))
                    .overflow_hidden()
                    .child(text),
            )
            .when(has_actions, |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(action_gap)
                        .children(self.actions),
                )
            });
        let foreground = if let Some(surface) = surface {
            CompositionLayer::new(controls_element, surface).into_any_element()
        } else {
            controls_element.into_any_element()
        };
        let pill = div()
            .id("address-pill")
            .role(Role::Button)
            .aria_label(self.display_text)
            .relative()
            .h(self.height)
            .w_full()
            .rounded(radius)
            .bg(self.colors.fill)
            .shadow(edge_light)
            .when(fallback, |el| {
                el.when_some(self.progress, |el, entity| {
                    el.child(AddressProgressView::new(entity, radius))
                })
            })
            .children(progress_probe)
            .children(shine_probe)
            .children(self.caption_probe)
            .when_some(self.on_activate, |el, handler| el.on_click(handler))
            .child(foreground);
        FocusStop::new(pill, radius)
    }
}

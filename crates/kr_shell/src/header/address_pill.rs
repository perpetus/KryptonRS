//! Inline address bar pill (`chrome_header.cpp:267-324, 417-426, 581-594, 1188-1204`).
//!
//! Displays the security-level icon (`Search`, `Lock`, `Info` in FixedFluent),
//! localized placeholder or URL text with DirectWrite-shaped ellipsis, and
//! dispatches click intents to open the address/command bar or security menu.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, IntoElement, Pixels, RenderOnce, Rgba, Role,
    SharedString, Window, div, px,
};
use kr_core::model::navigation::SecurityLevel;
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconArtwork, IconButton, IconRole, IconSurface,
    tokens::chrome::SINGLE_SIDEBAR,
};

use crate::address::progress::{AddressProgressState, AddressProgressView};

/// Click callback for pill or security icon activation.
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
    is_placeholder: bool,
    security: SecurityLevel,
    show_site_security: bool,
    single_sidebar: bool,
    height: Pixels,
    colors: AddressPillColors,
    on_activate: Option<ClickHandler>,
    on_security: Option<ClickHandler>,
    caption_probe: Option<AnyElement>,
    security_probe: Option<AnyElement>,
    actions: Vec<AnyElement>,
    progress: Option<Entity<AddressProgressState>>,
}

impl AddressPill {
    pub(crate) const fn new(
        display_text: SharedString,
        is_placeholder: bool,
        security: SecurityLevel,
        height: Pixels,
        colors: AddressPillColors,
    ) -> Self {
        Self {
            display_text,
            is_placeholder,
            security,
            show_site_security: true,
            single_sidebar: false,
            height,
            colors,
            on_activate: None,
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let outer_pad = if self.single_sidebar {
            SINGLE_SIDEBAR.address_outer_padding
        } else {
            theme.spacing.field_padding
        };
        let block_pad = if self.single_sidebar {
            SINGLE_SIDEBAR.address_outer_padding
        } else {
            px(0.0)
        };
        let text_inset = if self.single_sidebar && !self.is_placeholder {
            SINGLE_SIDEBAR.address_input_padding
        } else {
            px(0.0)
        };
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

        div()
            .id("address-pill")
            .role(Role::Button)
            .aria_label(t!("address-address"))
            .relative()
            .h(self.height)
            .w_full()
            .flex()
            .items_center()
            .px(outer_pad)
            .py(block_pad)
            .rounded(radius)
            .bg(self.colors.fill)
            .when_some(self.progress, |el, entity| {
                el.child(AddressProgressView::new(entity, radius))
            })
            .children(self.caption_probe)
            .when_some(self.on_activate, |el, handler| el.on_click(handler))
            .children(security_button)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(text_inset)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font_family(theme.typography.family.clone())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(theme.scale_font(theme.typography.size))
                    .text_color(text_color)
                    .child(self.display_text),
            )
            .children(self.actions)
    }
}

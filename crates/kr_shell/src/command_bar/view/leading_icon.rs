//! The engine or shortcut site shown before the address field's text.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ObjectFit, RenderImage, Role, SharedString, div, img};
use kr_core::model::address::AddressKeyword;
use kr_ui::{ActiveTheme as _, Icon, IconRole, IconSurface, IconView, tokens::search::OVERLAY};

use super::CommandBarView;
use crate::{ShellSession, command_bar::engine_icon::EngineIcon};

pub(super) enum LeadingIcon {
    Site {
        name: SharedString,
        image: Option<Arc<RenderImage>>,
    },
    Engine {
        name: SharedString,
        icon: EngineIcon,
    },
    /// The browser named no engine, or the field searches the open tabs.
    Search,
}

impl LeadingIcon {
    pub(super) fn new(keyword: Option<&AddressKeyword>, session: &ShellSession) -> Self {
        if let Some(keyword) = keyword {
            return Self::Site {
                name: SharedString::from(keyword.name.clone()),
                image: keyword.icon.and_then(|id| session.resolve_image(id)),
            };
        }
        session
            .store()
            .address_engine()
            .map_or(Self::Search, |engine| Self::Engine {
                name: SharedString::from(engine.name.clone()),
                icon: EngineIcon::of(engine, session),
            })
    }

    pub(super) fn render(self, cx: &App) -> AnyElement {
        let size = cx.theme().spacing.icon_size;
        let slot = div()
            .mr(OVERLAY.icon_gap)
            .min_w(size)
            .min_h(size)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0();
        match self {
            Self::Search => slot.child(plain(IconRole::Search, cx)).into_any_element(),
            Self::Site { name, image } => slot
                .id("command-bar-site")
                .role(Role::Image)
                .aria_label(name)
                .child(match image {
                    Some(image) => img(image)
                        .size(size)
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => plain(IconRole::Globe, cx),
                })
                .into_any_element(),
            Self::Engine { name, icon } => {
                let name: &str = &name;
                slot.id("command-bar-search-engine")
                    .role(Role::Image)
                    .aria_label(kr_i18n::t!("address-search-engine-current", engine = name))
                    .child(icon.render(size, cx))
                    .into_any_element()
            }
        }
    }
}

fn plain(role: IconRole, cx: &App) -> AnyElement {
    let theme = cx.theme();
    IconView::new(Icon::Role(role))
        .size(theme.spacing.icon_size)
        .color(theme.search.text)
        .surface(IconSurface::Menu)
        .into_any_element()
}

impl CommandBarView {
    /// Whether the caret stands right behind the icon of a shortcut's site.
    pub(super) fn at_shown_keyword(&self, cx: &App) -> bool {
        let selection = self.input.read(cx).selection_utf16();
        selection.start == 0
            && selection.end == 0
            && self.session.upgrade().is_some_and(|session| {
                let session = session.read(cx);
                session.store().command_bar().keyword.is_some()
            })
    }
}

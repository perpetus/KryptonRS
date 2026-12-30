//! What stands before the address field's text: the site that a shortcut such
//! as `!w` named, or a button with the search engine's icon.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ElementId, EntityInputHandler as _, Focusable as _, ObjectFit,
    RenderImage, Rgba, Role, SharedString, Stateful, Window, WindowHandle, canvas, div, img, px,
};
use kr_core::model::address::AddressKeyword;
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconRole, IconSurface, IconView,
    tokens::{engine_menu::ENGINE_MENU, search::OVERLAY},
};

use super::CommandBarView;
use crate::{
    ShellHost, ShellSession,
    chrome::tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    command_bar::{
        engine_icon::EngineIcon,
        engine_menu::{Closed, EngineMenu, EngineMenuView},
    },
};

const BUTTON: &str = "command-bar-search-engine";

pub(super) enum LeadingIcon {
    Site {
        name: SharedString,
        image: Option<Arc<RenderImage>>,
    },
    Engine {
        name: SharedString,
        icon: EngineIcon,
        can_change: bool,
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
            .address_engines()
            .map_or(Self::Search, |engines| Self::Engine {
                name: SharedString::from(engines.current.name.clone()),
                icon: EngineIcon::of(engines.current, session),
                can_change: engines.can_change,
            })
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
    pub(super) fn render_leading_icon(
        &self,
        leading: LeadingIcon,
        host: Rc<dyn ShellHost>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let size = cx.theme().spacing.icon_size;
        let slot = div()
            .relative()
            .mr(OVERLAY.icon_gap)
            .min_w(size)
            .min_h(size)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0();
        match leading {
            LeadingIcon::Search => slot.child(plain(IconRole::Search, cx)).into_any_element(),
            LeadingIcon::Site { name, image } => slot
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
            LeadingIcon::Engine {
                name,
                icon,
                can_change,
            } => {
                let button = self.engine_button(&name, icon, can_change, host, cx);
                if can_change {
                    let radius = cx.theme().resolve_radius(cx.theme().radii.button);
                    // A press leaves focus in the field, or its loss would end
                    // the request.
                    slot.child(FocusStop::new(button, radius).inset())
                } else {
                    slot.child(button)
                }
                .into_any_element()
            }
        }
    }

    /// Reaches out of its slot, so the text stays where it is without it.
    fn engine_button(
        &self,
        name: &str,
        icon: EngineIcon,
        can_change: bool,
        host: Rc<dyn ShellHost>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let size = theme.spacing.icon_size;
        let pressed = theme.palette.button_pressed;
        let radius = theme.resolve_radius(theme.radii.button);
        let open = self.engine_menu.is_some();
        let label = kr_i18n::t!("address-search-engine-current", engine = name);
        let height =
            (size + ENGINE_MENU.button_inset * 2.0).min(px(self.geometry.input_height_dip));
        let measured = Rc::clone(&self.engine_button);
        div()
            .id(BUTTON)
            .role(Role::Button)
            .aria_label(label.clone())
            .absolute()
            .left(-ENGINE_MENU.button_inset)
            .top((size - height) / 2.0)
            .h(height)
            .pl(ENGINE_MENU.button_inset)
            .rounded(radius)
            .flex()
            .items_center()
            .child(
                HoverFill::button(theme.palette.button_hover, radius)
                    .base(if open { pressed } else { Rgba::default() })
                    .pressed(pressed)
                    .enabled(can_change),
            )
            .child(icon.render(size, cx))
            .when(can_change, |button| {
                button
                    .aria_expanded(open)
                    .gap(ENGINE_MENU.chevron_gap)
                    .pr(ENGINE_MENU.chevron_gap)
                    .child(
                        div().opacity(ENGINE_MENU.chevron_opacity).child(
                            IconView::new(Icon::Role(IconRole::ChevronDown))
                                .size(ENGINE_MENU.chevron_size)
                                .color(theme.search.text)
                                .surface(IconSurface::Menu),
                        ),
                    )
                    .on_click(cx.listener(|bar, _, window, cx| {
                        bar.open_engine_menu(window, cx);
                        cx.stop_propagation();
                    }))
            })
            .on_hover(move |&hovered, window, cx| {
                let owner = ElementId::from(BUTTON);
                if hovered && !open {
                    tooltip_hover(owner, label.clone(), Rc::clone(&host), window, cx);
                } else {
                    tooltip_leave(&owner, cx);
                }
            })
            .child(
                canvas(
                    move |bounds, window, _| measured.set(window.visual_bounds(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }

    /// Opens the menu of search engines, or closes the open one.
    pub(super) fn open_engine_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine_menu.is_some() {
            self.close_engine_menu(cx);
            return;
        }
        let composing = self.input.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        if self.hidden || composing || !window.is_window_active() {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        tooltip_dismiss(cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        self.engine_menu = EngineMenu::open(&session, self.engine_button.get(), window, cx);
        cx.notify();
    }

    pub(super) fn close_engine_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.engine_menu.take() {
            menu.close(cx);
            cx.notify();
        }
    }

    /// Takes over the window of the menu that `open` belongs to, unless that
    /// menu closed before its window was there.
    pub(in crate::command_bar) fn keep_engine_menu(
        &mut self,
        open: &Rc<Cell<bool>>,
        popup: WindowHandle<EngineMenuView>,
    ) -> bool {
        let menu = self.engine_menu.as_mut().filter(|menu| menu.is(open));
        menu.map(|menu| menu.set_popup(popup)).is_some()
    }

    /// The menu closed by itself, or never opened.
    pub(in crate::command_bar) fn engine_menu_closed(
        &mut self,
        open: &Rc<Cell<bool>>,
        closed: Closed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.engine_menu.take_if(|menu| menu.is(open)).is_none() || self.hidden {
            return;
        }
        cx.notify();
        if closed == Closed::Deactivated && cx.active_window() != Some(window.window_handle()) {
            // This window was not the active one, so it saw nothing of that.
            self.request_dismiss(cx);
            return;
        }
        self.input.focus_handle(cx).focus(window, cx);
        if let Closed::Chosen(engine) = closed
            && let Some(session) = self.session.upgrade()
        {
            session.update(cx, |session, cx| session.choose_address_engine(engine, cx));
        }
    }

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

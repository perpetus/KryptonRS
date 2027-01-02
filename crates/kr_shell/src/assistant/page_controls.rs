//! The tabs that come along with a question, and the button that adds more.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Pixels, Role, SharedString, Stateful, Window, canvas,
    div,
};
use kr_core::{core::ids::TabId, state::chat_pages::ChatField};
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconRole, IconSurface, IconView,
    tokens::{chat_bar::CHAT_BAR, tab_picker::TAB_PICKER},
};

use super::{
    chat_tools::{Press, pressed, with_tooltip},
    tab_picker::tab_icon,
};
use crate::ShellSession;

/// Brings a tab along, or leaves it out.
pub(crate) type OnPage = Rc<dyn Fn(TabId, bool, &mut Window, &mut App)>;

pub(crate) struct PageControls<'a> {
    pub session: &'a ShellSession,
    pub field: ChatField,
    /// The list of tabs is open.
    pub open: bool,
    /// Keeps where its button is in the window.
    pub measured: Rc<Cell<Bounds<Pixels>>>,
    /// Opens the list.
    pub choose: Press,
    pub on_page: OnPage,
}

impl PageControls<'_> {
    pub(crate) fn render(self, cx: &App) -> Vec<AnyElement> {
        let store = self.session.store();
        let pages = store.chat_pages(self.field);
        let left_out = store.page_left_out(self.field);
        let mut controls = Vec::new();
        let (first, others) = match pages.split_first() {
            Some((first, others)) => (Some(*first), others),
            None => (None, [].as_slice()),
        };
        let shown = others.iter().take(TAB_PICKER.shown_tabs);
        let rest = others.len().saturating_sub(TAB_PICKER.shown_tabs);
        controls.extend(left_out.map(|page| self.add_page(page, cx)));
        controls.extend(first.and_then(|page| self.page(page, cx)));
        controls.extend(shown.filter_map(|page| self.small_page(*page, cx)));
        controls.extend((rest > 0).then(|| {
            div()
                .flex_none()
                .text_size(small(cx))
                .text_color(cx.theme().search.description)
                .child(format!("+{rest}"))
                .into_any_element()
        }));
        if store.has_tabs_to_bring() {
            controls.insert(0, self.choose_button(cx));
        }
        controls
    }

    /// Opens the list of tabs.
    fn choose_button(self, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        let label = kr_i18n::t!("assistant-add-tabs");
        let fill = theme.palette.button_pressed;
        let measured = self.measured;
        let button = div()
            .id("chat-add-tabs")
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(self.open)
            .relative()
            .flex_none()
            .size(CHAT_BAR.button_height)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(
                HoverFill::button(theme.palette.button_hover, radius)
                    .base(if self.open {
                        fill
                    } else {
                        gpui::Rgba::default()
                    })
                    .pressed(fill),
            )
            .child(glyph(IconRole::Add, CHAT_BAR.page_icon, cx))
            .on_click(pressed(self.choose))
            .child(
                canvas(
                    move |bounds, window, _| measured.set(window.visual_bounds(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        let button = with_tooltip("chat-add-tabs", button, label, self.session.host());
        FocusStop::new(button, radius).inset().into_any_element()
    }

    fn press(&self, page: TabId, bring: bool) -> Press {
        let on_page = Rc::clone(&self.on_page);
        Box::new(move |window, cx| on_page(page, bring, window, cx))
    }

    /// Brings back the page on screen, which the user left out.
    fn add_page(&self, page: TabId, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        let label = kr_i18n::t!("assistant-add-page");
        let button = div()
            .id("chat-add-page")
            .role(Role::Button)
            .aria_label(label.clone())
            .relative()
            .min_w_0()
            .h(CHAT_BAR.button_height)
            .px(CHAT_BAR.button_padding)
            .flex()
            .items_center()
            .rounded(radius)
            .text_size(small(cx))
            .text_color(theme.search.text)
            .child(
                HoverFill::button(theme.palette.button_hover, radius)
                    .pressed(theme.palette.button_pressed),
            )
            .child(div().truncate().child(label))
            .on_click(pressed(self.press(page, true)));
        let help = kr_i18n::t!("assistant-add-page-help");
        let button = with_tooltip("chat-add-page", button, help, self.session.host());
        FocusStop::new(button, radius).inset().into_any_element()
    }

    /// A tab with its title, and a button that leaves it out.
    fn page(&self, page: TabId, cx: &App) -> Option<AnyElement> {
        let tab = self.session.store().tabs().find(page)?;
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        let icon = tab.favicon.and_then(|id| self.session.resolve_image(id));
        let remove = self
            .remove_button("chat-page-remove".into(), page, cx)
            .size(CHAT_BAR.page_close)
            .child(glyph(IconRole::Close, CHAT_BAR.page_close_glyph, cx));
        let remove = with_tooltip(
            "chat-page-remove",
            remove,
            kr_i18n::t!("assistant-leave-out-page"),
            self.session.host(),
        );
        Some(
            div()
                .min_w_0()
                .max_w(CHAT_BAR.page_width)
                .h(CHAT_BAR.button_height)
                .pl(CHAT_BAR.button_padding)
                .pr(CHAT_BAR.button_gap)
                .flex()
                .items_center()
                .gap(CHAT_BAR.button_gap)
                .rounded(radius)
                .bg(theme.palette.button_hover)
                .text_size(small(cx))
                .text_color(theme.search.text)
                .child(tab_icon(icon, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(Arc::clone(&tab.title))),
                )
                .child(FocusStop::new(remove, radius).inset())
                .into_any_element(),
        )
    }

    /// One more tab, which shows only its icon and goes with a click.
    fn small_page(&self, page: TabId, cx: &App) -> Option<AnyElement> {
        let tab = self.session.store().tabs().find(page)?;
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        let icon = tab.favicon.and_then(|id| self.session.resolve_image(id));
        let id = ElementId::from(("chat-page", page.get()));
        let group = SharedString::from(format!("chat-page-{}", page.get()));
        let button = self
            .remove_button(id.clone(), page, cx)
            .group(group.clone())
            .size(CHAT_BAR.button_height)
            .bg(theme.palette.button_hover)
            .child(
                div()
                    .group_hover(group.clone(), |icon| icon.opacity(0.0))
                    .child(tab_icon(icon, cx)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.0)
                    .group_hover(group, |mark| mark.opacity(1.0))
                    .child(glyph(IconRole::Close, CHAT_BAR.page_close_glyph, cx)),
            );
        let text = kr_i18n::t!("assistant-leave-out-tab", title = tab.title.as_ref());
        let button = with_tooltip(id, button, text, self.session.host());
        Some(FocusStop::new(button, radius).inset().into_any_element())
    }

    fn remove_button(&self, id: ElementId, page: TabId, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(kr_i18n::t!("assistant-leave-out-page"))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(HoverFill::button(theme.palette.button_hover, radius))
            .on_click(pressed(self.press(page, false)))
    }
}

fn small(cx: &App) -> Pixels {
    let theme = cx.theme();
    theme.scale_font(theme.typography.size_small)
}

fn glyph(icon: IconRole, size: Pixels, cx: &App) -> IconView {
    IconView::new(Icon::Role(icon))
        .size(size)
        .color(cx.theme().search.text)
        .surface(IconSurface::Menu)
}
